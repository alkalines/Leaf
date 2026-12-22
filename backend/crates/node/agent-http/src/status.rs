//! Assembly of the full node status snapshot from the provider status ports,
//! the firewall, the operation registry, and the host readings.

use agent_api as api;
use agent_core::status::{ProviderStatus, ServiceHealth};

use crate::convert::{firewall_state_to_api, kind_to_api, public_ports_to_api, state_to_api};
use crate::server::ActionServer;

impl ActionServer {
    pub(crate) async fn build_status_snapshot(&self) -> api::StatusSnapshot {
        let host_stats = self.node_stats.read();
        let mut instances: Vec<api::InstanceSnapshot> = Vec::new();
        let mut pools: Vec<api::PoolSnapshot> = Vec::new();
        let mut locations: Vec<api::LocationSnapshot> = Vec::new();
        let mut services: Vec<api::ServiceHealth> = Vec::new();

        for provider in &self.status_providers {
            match provider.snapshot().await {
                Ok(snapshot) => merge_provider(
                    snapshot,
                    &mut instances,
                    &mut pools,
                    &mut locations,
                    &mut services,
                ),
                Err(error) => services.push(api::ServiceHealth {
                    service: "provider".to_owned(),
                    healthy: false,
                    version: None,
                    error: Some(error.to_string()),
                }),
            }
        }

        let mut firewall_instances = Vec::new();
        let mut firewall = api::FirewallStatus {
            available: self.firewall.is_some(),
            error: None,
            instances: Vec::new(),
        };
        if let Some(provider) = &self.firewall {
            let mut firewall_states = Vec::new();
            for instance in &instances {
                match provider.state(&instance.provider_id).await {
                    Ok(firewall_state) => firewall_states.push(firewall_state),
                    Err(leaf_kernel::error::DomainError::NotFound { .. }) => {}
                    Err(error) => {
                        firewall.available = false;
                        firewall.error = Some(crate::error::action_error(&error));
                    }
                }
            }
            for instance in &mut instances {
                if let Some(firewall_state) = firewall_states
                    .iter()
                    .find(|entry| entry.provider_id == instance.provider_id)
                {
                    instance.public_ports = public_ports_to_api(&firewall_state.public_ports);
                }
            }
            firewall_instances.extend(firewall_states.iter().map(firewall_state_to_api));
            if instances.is_empty() && firewall.available {
                match provider.state("__probe__").await {
                    Ok(_) | Err(leaf_kernel::error::DomainError::NotFound { .. }) => {}
                    Err(error) => {
                        firewall.available = false;
                        firewall.error = Some(crate::error::action_error(&error));
                    }
                }
            }
        } else {
            firewall.error = Some(api::ActionError::new(
                api::ErrorCode::Unsupported,
                "instance firewall",
            ));
        }
        firewall.instances = firewall_instances;

        // The panel-defined storage locations are what the agent created and
        // reconciled; report them with measured capacity so placement sees the
        // targets the node can actually place data on.
        let configured = self
            .node_config
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(config) = configured {
            merge_configured_locations(&mut locations, &config);
        }

        instances.sort_by(|left, right| left.provider_id.cmp(&right.provider_id));
        pools.sort_by(|left, right| left.name.cmp(&right.name));
        locations.sort_by(|left, right| left.name.cmp(&right.name));
        services.sort_by(|left, right| left.service.cmp(&right.service));

        api::StatusSnapshot {
            node_id: self.identity.node_id.clone(),
            observed_at_unix_ms: self.now_ms(),
            readings: api::NodeReadings {
                cpu_percent: host_stats.cpu_percent,
                memory_used_mb: host_stats.memory_used_mb,
                memory_total_mb: host_stats.memory_total_mb,
                disk_used_gb: host_stats.disk_used_gb,
                disk_total_gb: host_stats.disk_total_gb,
                rx_bytes: host_stats.rx_bytes,
                tx_bytes: host_stats.tx_bytes,
            },
            kinds: self.registry.kinds().into_iter().map(kind_to_api).collect(),
            software_versions: self.identity.software_versions.clone(),
            instances,
            pools,
            locations,
            firewall,
            services,
            operations: self.operations.list(),
        }
    }
}

/// Overlay the node's configured storage locations onto the provider-reported
/// ones: a configured location replaces a provider location with the same name,
/// keeping the provider's capacity when a block location cannot be measured.
fn merge_configured_locations(
    locations: &mut Vec<api::LocationSnapshot>,
    config: &api::NodeConfig,
) {
    for location in &config.storage_locations {
        let snapshot = configured_location_snapshot(location, &config.allowed_storage_parents);
        if let Some(existing) = locations
            .iter_mut()
            .find(|entry| entry.name == snapshot.name)
        {
            let total = snapshot.total_bytes.or(existing.total_bytes);
            let used = snapshot.used_bytes.or(existing.used_bytes);
            let free = snapshot.free_bytes.or(existing.free_bytes);
            *existing = api::LocationSnapshot {
                total_bytes: total,
                used_bytes: used,
                free_bytes: free,
                ..snapshot
            };
        } else {
            locations.push(snapshot);
        }
    }
}

fn configured_location_snapshot(
    location: &api::StorageLocation,
    allowed_parents: &[String],
) -> api::LocationSnapshot {
    match location.kind {
        api::LocationKind::Directory => {
            let measured = location.path.as_deref().and_then(|path| {
                agent_core::location::measure_directory_location(path, allowed_parents).ok()
            });
            let path = measured.as_ref().map_or_else(
                || location.path.clone(),
                |directory| Some(directory.path.to_string_lossy().into_owned()),
            );
            api::LocationSnapshot {
                name: location.name.clone(),
                kind: api::LocationKind::Directory,
                path,
                source: None,
                purpose: location.purpose,
                pool_driver: location.pool_driver.clone(),
                total_bytes: measured
                    .as_ref()
                    .and_then(|directory| directory.total_bytes),
                used_bytes: measured.as_ref().and_then(|directory| directory.used_bytes),
                free_bytes: measured.as_ref().and_then(|directory| directory.free_bytes),
            }
        }
        api::LocationKind::Block => api::LocationSnapshot {
            name: location.name.clone(),
            kind: api::LocationKind::Block,
            path: None,
            source: location.source.clone(),
            purpose: location.purpose,
            pool_driver: location.pool_driver.clone(),
            total_bytes: None,
            used_bytes: None,
            free_bytes: None,
        },
    }
}

fn merge_provider(
    snapshot: ProviderStatus,
    instances: &mut Vec<api::InstanceSnapshot>,
    pools: &mut Vec<api::PoolSnapshot>,
    locations: &mut Vec<api::LocationSnapshot>,
    services: &mut Vec<api::ServiceHealth>,
) {
    services.push(service_to_api(snapshot.service));
    for instance in snapshot.instances {
        instances.push(api::InstanceSnapshot {
            provider_id: instance.provider_id,
            kind: kind_to_api(instance.kind),
            state: state_to_api(instance.state),
            uptime_seconds: instance.uptime_seconds,
            rx_bytes: instance.rx_bytes,
            tx_bytes: instance.tx_bytes,
            cpu_percent: instance.cpu_percent,
            memory_used_mb: instance.memory_used_mb,
            memory_limit_mb: instance.memory_limit_mb,
            disk_used_bytes: instance.disk_used_bytes,
            public_ports: Vec::new(),
        });
    }
    for pool in snapshot.pools {
        pools.push(api::PoolSnapshot {
            name: pool.name,
            driver: pool.driver,
            source: pool.source,
            total_bytes: pool.total_bytes,
            used_bytes: pool.used_bytes,
            free_bytes: pool.free_bytes,
            configuration: pool.configuration,
        });
    }
    for location in snapshot.locations {
        locations.push(api::LocationSnapshot {
            name: location.name,
            kind: location_kind_to_api(location.kind),
            path: location.path,
            source: location.source,
            purpose: location_purpose_to_api(location.purpose),
            pool_driver: location.pool_driver,
            total_bytes: location.total_bytes,
            used_bytes: location.used_bytes,
            free_bytes: location.free_bytes,
        });
    }
}

fn service_to_api(health: ServiceHealth) -> api::ServiceHealth {
    api::ServiceHealth {
        service: health.service,
        healthy: health.healthy,
        version: health.version,
        error: health.error,
    }
}

fn location_kind_to_api(kind: agent_core::location::LocationKind) -> api::LocationKind {
    match kind {
        agent_core::location::LocationKind::Directory => api::LocationKind::Directory,
        agent_core::location::LocationKind::Block => api::LocationKind::Block,
    }
}

fn location_purpose_to_api(purpose: agent_core::location::LocationPurpose) -> api::LocationPurpose {
    match purpose {
        agent_core::location::LocationPurpose::InstanceDisks => api::LocationPurpose::InstanceDisks,
        agent_core::location::LocationPurpose::GameData => api::LocationPurpose::GameData,
        agent_core::location::LocationPurpose::Backups => api::LocationPurpose::Backups,
        agent_core::location::LocationPurpose::Archives => api::LocationPurpose::Archives,
    }
}
