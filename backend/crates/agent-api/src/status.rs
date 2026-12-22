//! The full node status snapshot: readings, instances, pools, locations,
//! firewall state, service health and running operations.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::envelope::ActionError;
use crate::firewall::{InstanceFirewallState, PublicPort};
use crate::instance::{InstanceKind, InstanceState};
use crate::operation::Operation;

/// The node's resource readings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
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

/// One instance the node holds, with the runtime data the panel reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstanceSnapshot {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The instance's state, including starting and stopping.
    pub state: InstanceState,
    /// Seconds the instance has been running; zero when not running.
    #[serde(default)]
    pub uptime_seconds: u64,
    /// Bytes received by the instance.
    #[serde(default)]
    pub rx_bytes: u64,
    /// Bytes transmitted by the instance.
    #[serde(default)]
    pub tx_bytes: u64,
    /// CPU load, as a percentage of one core, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f64>,
    /// Memory in use, in megabytes, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_used_mb: Option<u64>,
    /// Memory limit, in megabytes, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_limit_mb: Option<u64>,
    /// Disk in use, in bytes, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_used_bytes: Option<u64>,
    /// The forwarded public ports, when the firewall holds any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public_ports: Vec<PublicPort>,
}

/// One storage pool with its capacity and usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolSnapshot {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's source, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Total capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    /// Free capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_bytes: Option<u64>,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
}

/// One storage location with its capacity and usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationSnapshot {
    /// The location name.
    pub name: String,
    /// The location kind (`directory` or `block`).
    pub kind: crate::node::LocationKind,
    /// The host path or device-level source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The device-level source for a block location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: crate::node::LocationPurpose,
    /// The Incus pool driver, for an instance location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_driver: Option<String>,
    /// Total capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    /// Free capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_bytes: Option<u64>,
}

/// The node firewall's state in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FirewallStatus {
    /// Whether the firewall is usable.
    pub available: bool,
    /// Why the firewall is unavailable, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ActionError>,
    /// Each instance's firewall state, including its active mappings.
    #[serde(default)]
    pub instances: Vec<InstanceFirewallState>,
}

/// The health of one service the node depends on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceHealth {
    /// The service name (`incus`, `wings`, `agent`).
    pub service: String,
    /// Whether the service answered.
    pub healthy: bool,
    /// The service version, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Why the service is unhealthy, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The full status snapshot the panel reads on its heartbeat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusSnapshot {
    /// The node id.
    pub node_id: String,
    /// When the snapshot was taken, in milliseconds since the Unix epoch.
    pub observed_at_unix_ms: i64,
    /// The node's resource readings.
    pub readings: NodeReadings,
    /// The instance kinds the node hosts.
    #[serde(default)]
    pub kinds: Vec<InstanceKind>,
    /// Software versions keyed by name.
    #[serde(default)]
    pub software_versions: BTreeMap<String, String>,
    /// Every instance on the node.
    #[serde(default)]
    pub instances: Vec<InstanceSnapshot>,
    /// Every storage pool on the node.
    #[serde(default)]
    pub pools: Vec<PoolSnapshot>,
    /// Every storage location on the node.
    #[serde(default)]
    pub locations: Vec<LocationSnapshot>,
    /// The firewall state with active mappings.
    #[serde(default)]
    pub firewall: FirewallStatus,
    /// The health of Wings and Incus.
    #[serde(default)]
    pub services: Vec<ServiceHealth>,
    /// The operations currently running or recently finished.
    #[serde(default)]
    pub operations: Vec<Operation>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::ErrorCode;
    use crate::node::{LocationKind, LocationPurpose};
    use serde_json::json;

    #[test]
    fn an_instance_snapshot_keeps_optional_readings_absent_when_unknown() {
        let snapshot = InstanceSnapshot {
            provider_id: "leaf-1".to_owned(),
            kind: InstanceKind::Container,
            state: InstanceState::Starting,
            uptime_seconds: 0,
            rx_bytes: 10,
            tx_bytes: 20,
            cpu_percent: None,
            memory_used_mb: None,
            memory_limit_mb: None,
            disk_used_bytes: None,
            public_ports: Vec::new(),
        };
        let encoded = serde_json::to_value(&snapshot).expect("encoded");
        assert_eq!(encoded["state"], "starting");
        assert_eq!(encoded["kind"], "container");
        assert!(encoded.get("cpu_percent").is_none());
        assert!(encoded.get("public_ports").is_none());
        let decoded: InstanceSnapshot = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn a_pool_snapshot_round_trips_with_capacity_and_usage() {
        let pool = PoolSnapshot {
            name: "leaf".to_owned(),
            driver: "zfs".to_owned(),
            source: Some("tank/leaf".to_owned()),
            total_bytes: Some(1000),
            used_bytes: Some(250),
            free_bytes: Some(750),
            configuration: BTreeMap::from([("size".to_owned(), "1000".to_owned())]),
        };
        let decoded: PoolSnapshot =
            serde_json::from_value(serde_json::to_value(&pool).expect("encoded")).expect("decoded");
        assert_eq!(decoded, pool);
    }

    #[test]
    fn a_location_snapshot_round_trips() {
        let location = LocationSnapshot {
            name: "data".to_owned(),
            kind: LocationKind::Directory,
            path: Some("/data/servers".to_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
            total_bytes: Some(1000),
            used_bytes: Some(100),
            free_bytes: Some(900),
        };
        let encoded = serde_json::to_value(&location).expect("encoded");
        assert_eq!(encoded["kind"], "directory");
        assert!(encoded.get("source").is_none());
        let decoded: LocationSnapshot = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, location);
    }

    #[test]
    fn a_status_snapshot_round_trips_with_health_and_firewall_state() {
        let snapshot = StatusSnapshot {
            node_id: "node-1".to_owned(),
            observed_at_unix_ms: 1_700_000_000_000,
            readings: NodeReadings {
                cpu_percent: 5.0,
                memory_used_mb: 512,
                memory_total_mb: 4096,
                disk_used_gb: 10,
                disk_total_gb: 100,
                rx_bytes: 100,
                tx_bytes: 200,
            },
            kinds: vec![InstanceKind::Vm, InstanceKind::Game],
            software_versions: BTreeMap::from([("wings".to_owned(), "1.0".to_owned())]),
            instances: Vec::new(),
            pools: Vec::new(),
            locations: Vec::new(),
            firewall: FirewallStatus {
                available: false,
                error: Some(ActionError::new(ErrorCode::Unavailable, "nft is missing")),
                instances: Vec::new(),
            },
            services: vec![ServiceHealth {
                service: "wings".to_owned(),
                healthy: false,
                version: None,
                error: Some("connection refused".to_owned()),
            }],
            operations: vec![Operation::new("op-1", "instance.create")],
        };
        let encoded = serde_json::to_value(&snapshot).expect("encoded");
        assert_eq!(encoded["firewall"]["available"], false);
        assert_eq!(encoded["services"][0]["service"], "wings");
        assert_eq!(encoded["operations"][0]["id"], "op-1");
        let decoded: StatusSnapshot = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn a_minimal_snapshot_decodes_with_defaults() {
        let snapshot: StatusSnapshot = serde_json::from_value(json!({
            "node_id": "node-1",
            "observed_at_unix_ms": 0,
            "readings": {},
        }))
        .expect("decoded");
        assert_eq!(snapshot.instances, Vec::new());
        assert_eq!(snapshot.services, Vec::new());
    }
}
