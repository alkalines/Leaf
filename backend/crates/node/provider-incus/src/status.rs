//! `StatusProvider` for Incus: one recursive instance listing, a slower cached
//! pool read, and the daemon's version.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use agent_core::kind::InstanceKind;
use agent_core::location::{LocationKind, LocationPurpose};
use agent_core::state::InstanceState;
use agent_core::status::{
    InstanceSnapshot, LocationSnapshot, PoolSnapshot, ProviderStatus, ServiceHealth, StatusProvider,
};
use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use serde_json::Value;

use crate::api::{IncusStatus, parse_size_mb, status_of};
use crate::capabilities::{metadata_array, string_field};
use crate::provider::{IncusProvider, domain_error};

/// How long a pool read stays fresh between status snapshots.
const POOL_CACHE_TTL: Duration = Duration::from_secs(15);

#[async_trait]
impl StatusProvider for IncusProvider {
    fn supports_status(&self) -> bool {
        true
    }

    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        let response = match self
            .api()
            .request("GET", "/instances?recursion=1", None)
            .await
        {
            Ok(response) => response,
            Err(error) => {
                return Ok(unhealthy(&domain_error(&error).to_string()));
            }
        };
        let now = Timestamp::now();
        let instances = metadata_array(&response)
            .iter()
            .filter_map(|entry| instance_snapshot(entry, now))
            .collect();
        let pools = match self.pools().await {
            Ok(pools) => pools,
            Err(reason) => return Ok(unhealthy(&reason)),
        };
        let locations = pools.iter().map(location_from_pool).collect();
        let version = self.version().await;

        Ok(ProviderStatus {
            service: ServiceHealth {
                service: "incus".to_owned(),
                healthy: true,
                version,
                error: None,
            },
            instances,
            pools,
            locations,
        })
    }
}

fn unhealthy(reason: &str) -> ProviderStatus {
    ProviderStatus {
        service: ServiceHealth {
            service: "incus".to_owned(),
            healthy: false,
            version: None,
            error: Some(reason.to_owned()),
        },
        ..ProviderStatus::default()
    }
}

impl IncusProvider {
    /// Read the storage pools, reusing a read younger than the slow cadence.
    async fn pools(&self) -> Result<Vec<PoolSnapshot>, String> {
        let now = Instant::now();
        if let Some((at, pools)) = self.cached_pools()
            && now.duration_since(at) < POOL_CACHE_TTL
        {
            return Ok(pools);
        }
        let response = self
            .api()
            .request("GET", "/storage-pools?recursion=1", None)
            .await
            .map_err(|error| domain_error(&error).to_string())?;
        let pools: Vec<PoolSnapshot> = metadata_array(&response)
            .iter()
            .map(pool_snapshot)
            .collect();
        self.store_pools(now, pools.clone());
        Ok(pools)
    }

    /// The daemon's software version, when it answers.
    async fn version(&self) -> Option<String> {
        let response = self.api().request("GET", "", None).await.ok()?;
        response
            .pointer("/metadata/environment/server_version")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }
}

fn pool_snapshot(entry: &Value) -> PoolSnapshot {
    let configuration: BTreeMap<String, String> = entry
        .get("config")
        .and_then(Value::as_object)
        .map_or_default(|config| {
            config
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect()
        });
    let source = configuration
        .get("source")
        .or_else(|| configuration.get("zfs.pool_name"))
        .or_else(|| configuration.get("lvm.vg_name"))
        .cloned();
    let total_bytes = entry
        .get("total")
        .and_then(Value::as_u64)
        .filter(|total| *total > 0);
    let used_bytes = entry.get("used").and_then(Value::as_u64);
    let free_bytes = total_bytes
        .zip(used_bytes)
        .map(|(total, used)| total.saturating_sub(used));
    PoolSnapshot {
        name: string_field(entry, "name"),
        driver: string_field(entry, "driver"),
        source,
        total_bytes,
        used_bytes,
        free_bytes,
        configuration,
    }
}

fn location_from_pool(pool: &PoolSnapshot) -> LocationSnapshot {
    let directory = pool.driver == "dir";
    LocationSnapshot {
        name: pool.name.clone(),
        kind: if directory {
            LocationKind::Directory
        } else {
            LocationKind::Block
        },
        path: if directory { pool.source.clone() } else { None },
        source: if directory { None } else { pool.source.clone() },
        purpose: LocationPurpose::InstanceDisks,
        pool_driver: Some(pool.driver.clone()),
        total_bytes: pool.total_bytes,
        used_bytes: pool.used_bytes,
        free_bytes: pool.free_bytes,
    }
}

fn instance_snapshot(entry: &Value, now: Timestamp) -> Option<InstanceSnapshot> {
    let name = string_field(entry, "name");
    if name.is_empty() {
        return None;
    }
    let provider_id = name.strip_prefix("leaf-").unwrap_or(&name).to_owned();
    let kind = if entry.get("type").and_then(Value::as_str) == Some("virtual-machine") {
        InstanceKind::Vm
    } else {
        InstanceKind::Container
    };
    let state_value = entry.get("state").unwrap_or(entry);
    let status_word = state_value
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| entry.get("status").and_then(Value::as_str))
        .unwrap_or("Stopped");
    let state = state_of_status(status_of(status_word));
    let uptime_seconds = if matches!(state, InstanceState::Running | InstanceState::Starting) {
        uptime_seconds(state_value, now)
    } else {
        0
    };
    let (rx_bytes, tx_bytes) = network_counters(state_value);
    let memory_used_mb = state_value
        .pointer("/memory/usage")
        .and_then(Value::as_u64)
        .map(|bytes| bytes / (1024 * 1024));
    let memory_limit_mb = entry
        .pointer("/expanded_config/limits.memory")
        .or_else(|| entry.pointer("/config/limits.memory"))
        .and_then(Value::as_str)
        .map(parse_size_mb)
        .filter(|limit| *limit > 0);
    let disk_used_bytes = disk_usage(state_value);

    Some(InstanceSnapshot {
        provider_id,
        kind,
        state,
        uptime_seconds,
        rx_bytes,
        tx_bytes,
        cpu_percent: None,
        memory_used_mb,
        memory_limit_mb,
        disk_used_bytes,
    })
}

fn state_of_status(status: IncusStatus) -> InstanceState {
    match status {
        IncusStatus::Creating => InstanceState::Provisioning,
        IncusStatus::Starting => InstanceState::Starting,
        IncusStatus::Running => InstanceState::Running,
        IncusStatus::Stopping => InstanceState::Stopping,
        IncusStatus::Stopped => InstanceState::Stopped,
        IncusStatus::Error => InstanceState::Error,
        IncusStatus::Deleting => InstanceState::Deleting,
    }
}

fn uptime_seconds(state: &Value, now: Timestamp) -> u64 {
    let Some(started_at) = state.get("started_at").and_then(Value::as_str) else {
        return 0;
    };
    let Ok(started_at) = started_at.parse::<Timestamp>() else {
        return 0;
    };
    let elapsed_ms = now
        .as_millisecond()
        .saturating_sub(started_at.as_millisecond());
    u64::try_from(elapsed_ms / 1_000).unwrap_or(0)
}

fn network_counters(state: &Value) -> (u64, u64) {
    let Some(network) = state.get("network").and_then(Value::as_object) else {
        return (0, 0);
    };
    network
        .iter()
        .filter(|(name, _)| name.as_str() != "lo")
        .fold((0_u64, 0_u64), |(rx, tx), (_, interface)| {
            let counters = interface.get("counters");
            (
                rx.saturating_add(
                    counters
                        .and_then(|counters| counters.get("bytes_received"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                ),
                tx.saturating_add(
                    counters
                        .and_then(|counters| counters.get("bytes_sent"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                ),
            )
        })
}

fn disk_usage(state: &Value) -> Option<u64> {
    let disks = state.get("disk").and_then(Value::as_object)?;
    disks
        .get("root")
        .and_then(|disk| disk.get("usage"))
        .and_then(Value::as_u64)
        .or_else(|| {
            Some(
                disks
                    .values()
                    .filter_map(|disk| disk.get("usage").and_then(Value::as_u64))
                    .sum(),
            )
        })
}
