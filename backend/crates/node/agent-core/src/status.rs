//! The node status snapshot port: provider readings, firewall state and
//! deterministic assembly.

use std::collections::BTreeMap;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::firewall::InstanceFirewallState;
use crate::kind::InstanceKind;
use crate::location::{LocationKind, LocationPurpose};
use crate::state::InstanceState;

/// The node's resource readings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeReadings {
    /// CPU load across the node, as a percentage.
    pub cpu_percent: f64,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
    /// Bytes received by the node's interfaces.
    pub rx_bytes: u64,
    /// Bytes transmitted by the node's interfaces.
    pub tx_bytes: u64,
}

/// One instance the node holds.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceSnapshot {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The instance's state, including starting and stopping.
    pub state: InstanceState,
    /// Seconds the instance has been running; zero when not running.
    pub uptime_seconds: u64,
    /// Bytes received by the instance.
    pub rx_bytes: u64,
    /// Bytes transmitted by the instance.
    pub tx_bytes: u64,
    /// CPU load, as a percentage of one core, when reported.
    pub cpu_percent: Option<f64>,
    /// Memory in use, in megabytes, when reported.
    pub memory_used_mb: Option<u64>,
    /// Memory limit, in megabytes, when reported.
    pub memory_limit_mb: Option<u64>,
    /// Disk in use, in bytes, when reported.
    pub disk_used_bytes: Option<u64>,
}

/// One storage pool with its capacity and usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSnapshot {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's source, when it has one.
    pub source: Option<String>,
    /// Total capacity in bytes, when measurable.
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when measurable.
    pub used_bytes: Option<u64>,
    /// Free capacity in bytes, when measurable.
    pub free_bytes: Option<u64>,
    /// Pool configuration keys and values.
    pub configuration: BTreeMap<String, String>,
}

/// One storage location with its capacity and usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationSnapshot {
    /// The location name.
    pub name: String,
    /// Whether it is a directory or a block source.
    pub kind: LocationKind,
    /// The host directory path for a directory location.
    pub path: Option<String>,
    /// The device-level source for a block location.
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: LocationPurpose,
    /// The Incus pool driver, for an instance location.
    pub pool_driver: Option<String>,
    /// Total capacity in bytes, when measurable.
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when measurable.
    pub used_bytes: Option<u64>,
    /// Free capacity in bytes, when measurable.
    pub free_bytes: Option<u64>,
}

/// The node firewall's state in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FirewallSnapshot {
    /// Whether the firewall is usable.
    pub available: bool,
    /// Why the firewall is unavailable, when it is.
    pub error: Option<String>,
    /// Each instance's firewall state, including its active mappings.
    pub instances: Vec<InstanceFirewallState>,
}

/// The health of one service the node depends on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServiceHealth {
    pub service: String,
    /// Whether the service answered.
    pub healthy: bool,
    /// The service version, when known.
    pub version: Option<String>,
    /// Why the service is unhealthy, when it is.
    pub error: Option<String>,
}

/// One provider's contribution to the node status snapshot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderStatus {
    /// The provider's service health.
    pub service: ServiceHealth,
    /// The instances the provider holds.
    pub instances: Vec<InstanceSnapshot>,
    /// The pools the provider holds.
    pub pools: Vec<PoolSnapshot>,
    /// The locations the provider holds.
    pub locations: Vec<LocationSnapshot>,
}

/// The node's full status snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusSnapshot {
    /// The node id.
    pub node_id: String,
    /// When the snapshot was taken, in milliseconds since the Unix epoch.
    pub observed_at_unix_ms: i64,
    /// The node's resource readings.
    pub readings: NodeReadings,
    /// The instance kinds the node hosts.
    pub kinds: Vec<InstanceKind>,
    /// Software versions keyed by name.
    pub software_versions: BTreeMap<String, String>,
    /// Every instance on the node.
    pub instances: Vec<InstanceSnapshot>,
    /// Every storage pool on the node.
    pub pools: Vec<PoolSnapshot>,
    /// Every storage location on the node.
    pub locations: Vec<LocationSnapshot>,
    /// The firewall state with active mappings.
    pub firewall: FirewallSnapshot,
    /// The health of each service the node depends on.
    pub services: Vec<ServiceHealth>,
}

/// Everything the snapshot assembly combines.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotInput {
    /// The node id.
    pub node_id: String,
    /// When the snapshot was taken, in milliseconds since the Unix epoch.
    pub observed_at_unix_ms: i64,
    /// The node's resource readings.
    pub readings: NodeReadings,
    /// The instance kinds the node hosts.
    pub kinds: Vec<InstanceKind>,
    /// Software versions keyed by name.
    pub software_versions: BTreeMap<String, String>,
    /// Each provider's readings.
    pub providers: Vec<ProviderStatus>,
    /// The firewall's state.
    pub firewall: FirewallSnapshot,
}

/// Combine provider readings and firewall state into one deterministic
/// snapshot, sorted by provider id, pool name, location name and service name.
#[must_use]
pub fn assemble_snapshot(input: SnapshotInput) -> StatusSnapshot {
    let mut instances = Vec::new();
    let mut pools = Vec::new();
    let mut locations = Vec::new();
    let mut services = Vec::new();
    for provider in input.providers {
        instances.extend(provider.instances);
        pools.extend(provider.pools);
        locations.extend(provider.locations);
        services.push(provider.service);
    }
    instances.sort_by(|left, right| left.provider_id.cmp(&right.provider_id));
    pools.sort_by(|left, right| left.name.cmp(&right.name));
    locations.sort_by(|left, right| left.name.cmp(&right.name));
    services.sort_by(|left, right| left.service.cmp(&right.service));
    StatusSnapshot {
        node_id: input.node_id,
        observed_at_unix_ms: input.observed_at_unix_ms,
        readings: input.readings,
        kinds: input.kinds,
        software_versions: input.software_versions,
        instances,
        pools,
        locations,
        firewall: input.firewall,
        services,
    }
}

/// A provider's contribution to the node status snapshot.
#[async_trait]
pub trait StatusProvider: Send + Sync {
    /// Whether the provider serves status snapshots.
    fn supports_status(&self) -> bool {
        false
    }

    /// Read the provider's part of the snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// status snapshots, or the provider's own failure.
    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        Err(DomainError::unsupported("status snapshot"))
    }
}

/// A deterministic status provider for tests and the mock agent.
#[cfg(any(test, feature = "mock"))]
#[derive(Debug, Clone, Default)]
pub struct MockStatusProvider;

#[cfg(any(test, feature = "mock"))]
impl MockStatusProvider {
    /// Build the deterministic mock status provider.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

#[cfg(any(test, feature = "mock"))]
#[async_trait]
impl StatusProvider for MockStatusProvider {
    fn supports_status(&self) -> bool {
        true
    }

    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        const GIB: u64 = 1024 * 1024 * 1024;
        Ok(ProviderStatus {
            service: ServiceHealth {
                service: "mock".to_owned(),
                healthy: true,
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                error: None,
            },
            instances: vec![
                InstanceSnapshot {
                    provider_id: "mock-container".to_owned(),
                    kind: InstanceKind::Container,
                    state: InstanceState::Starting,
                    uptime_seconds: 0,
                    rx_bytes: 0,
                    tx_bytes: 0,
                    cpu_percent: None,
                    memory_used_mb: None,
                    memory_limit_mb: None,
                    disk_used_bytes: None,
                },
                InstanceSnapshot {
                    provider_id: "mock-game".to_owned(),
                    kind: InstanceKind::Game,
                    state: InstanceState::Running,
                    uptime_seconds: 3600,
                    rx_bytes: 1024,
                    tx_bytes: 2048,
                    cpu_percent: Some(5.0),
                    memory_used_mb: Some(128),
                    memory_limit_mb: Some(1024),
                    disk_used_bytes: Some(4096),
                },
            ],
            pools: vec![PoolSnapshot {
                name: "local".to_owned(),
                driver: "dir".to_owned(),
                source: Some("/var/lib/incus/disks/leaf".to_owned()),
                total_bytes: Some(100 * GIB),
                used_bytes: Some(10 * GIB),
                free_bytes: Some(90 * GIB),
                configuration: BTreeMap::new(),
            }],
            locations: vec![LocationSnapshot {
                name: "mock".to_owned(),
                kind: LocationKind::Directory,
                path: Some("/var/lib/pelican/volumes".to_owned()),
                source: None,
                purpose: LocationPurpose::GameData,
                pool_driver: None,
                total_bytes: Some(100 * GIB),
                used_bytes: Some(GIB),
                free_bytes: Some(99 * GIB),
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(id: &str, kind: InstanceKind, state: InstanceState) -> InstanceSnapshot {
        InstanceSnapshot {
            provider_id: id.to_owned(),
            kind,
            state,
            uptime_seconds: 42,
            rx_bytes: 100,
            tx_bytes: 200,
            cpu_percent: Some(1.5),
            memory_used_mb: Some(64),
            memory_limit_mb: Some(512),
            disk_used_bytes: Some(1024),
        }
    }

    fn pool(name: &str) -> PoolSnapshot {
        PoolSnapshot {
            name: name.to_owned(),
            driver: "dir".to_owned(),
            source: Some("/var/lib/incus/disks/leaf".to_owned()),
            total_bytes: Some(1000),
            used_bytes: Some(250),
            free_bytes: Some(750),
            configuration: BTreeMap::new(),
        }
    }

    fn location(name: &str) -> LocationSnapshot {
        LocationSnapshot {
            name: name.to_owned(),
            kind: LocationKind::Directory,
            path: Some("/data/servers".to_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
            total_bytes: Some(1000),
            used_bytes: Some(100),
            free_bytes: Some(900),
        }
    }

    fn health(service: &str) -> ServiceHealth {
        ServiceHealth {
            service: service.to_owned(),
            healthy: true,
            version: Some("1.0".to_owned()),
            error: None,
        }
    }

    #[test]
    fn assembling_merges_providers_and_firewall_deterministically() {
        let provider_a = ProviderStatus {
            service: health("incus"),
            instances: vec![
                instance("leaf-b", InstanceKind::Container, InstanceState::Starting),
                instance("leaf-a", InstanceKind::Vm, InstanceState::Running),
            ],
            pools: vec![pool("zfs"), pool("leaf")],
            locations: vec![location("data")],
        };
        let provider_b = ProviderStatus {
            service: health("wings"),
            instances: vec![instance(
                "game-1",
                InstanceKind::Game,
                InstanceState::Stopping,
            )],
            pools: Vec::new(),
            locations: Vec::new(),
        };
        let input = SnapshotInput {
            node_id: "node-1".to_owned(),
            observed_at_unix_ms: 1_700_000_000_000,
            readings: NodeReadings {
                cpu_percent: 10.0,
                memory_used_mb: 100,
                memory_total_mb: 1000,
                disk_used_gb: 1,
                disk_total_gb: 10,
                rx_bytes: 10,
                tx_bytes: 20,
            },
            kinds: vec![
                InstanceKind::Vm,
                InstanceKind::Container,
                InstanceKind::Game,
            ],
            software_versions: BTreeMap::from([("incus".to_owned(), "6.0".to_owned())]),
            providers: vec![provider_b, provider_a],
            firewall: FirewallSnapshot {
                available: true,
                error: None,
                instances: Vec::new(),
            },
        };

        let snapshot = assemble_snapshot(input);

        assert_eq!(snapshot.node_id, "node-1");
        assert_eq!(snapshot.observed_at_unix_ms, 1_700_000_000_000);
        let ids: Vec<&str> = snapshot
            .instances
            .iter()
            .map(|instance| instance.provider_id.as_str())
            .collect();
        assert_eq!(ids, vec!["game-1", "leaf-a", "leaf-b"]);
        let states: Vec<InstanceState> = snapshot
            .instances
            .iter()
            .map(|instance| instance.state)
            .collect();
        assert_eq!(
            states,
            vec![
                InstanceState::Stopping,
                InstanceState::Running,
                InstanceState::Starting
            ]
        );
        let pools: Vec<&str> = snapshot
            .pools
            .iter()
            .map(|pool| pool.name.as_str())
            .collect();
        assert_eq!(pools, vec!["leaf", "zfs"]);
        let services: Vec<&str> = snapshot
            .services
            .iter()
            .map(|service| service.service.as_str())
            .collect();
        assert_eq!(services, vec!["incus", "wings"]);
        assert!(snapshot.firewall.available);
        assert_eq!(snapshot.locations.len(), 1);
    }

    #[test]
    fn the_mock_status_provider_is_deterministic_and_complete() {
        let mock = MockStatusProvider::new();
        let first = futures::executor::block_on(mock.snapshot()).expect("a snapshot");
        let second = futures::executor::block_on(mock.snapshot()).expect("a snapshot");

        assert_eq!(first, second);
        assert_ne!(first.instances, Vec::new());
        assert_ne!(first.pools, Vec::new());
        assert_ne!(first.locations, Vec::new());
        assert!(first.service.healthy);
        assert!(
            first
                .instances
                .iter()
                .any(|instance| instance.state == InstanceState::Starting),
            "the mock reports a starting instance"
        );
    }

    #[tokio::test]
    async fn an_unsupported_provider_answers_unsupported() {
        struct NoStatus;
        impl StatusProvider for NoStatus {}

        let error = NoStatus.snapshot().await.expect_err("unsupported status");
        assert!(matches!(
            error,
            leaf_kernel::error::DomainError::Unsupported(_)
        ));
    }

    #[tokio::test]
    async fn a_status_provider_declares_support() {
        let mock = MockStatusProvider::new();
        assert!(mock.supports_status());
    }
}
