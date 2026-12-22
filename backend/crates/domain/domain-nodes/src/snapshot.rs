//! The node status snapshot: readings, reported instances, and the storage
//! inventory a node reports on the heartbeat.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::gateway::InstanceState;
/// Whether a storage location is a directory or a block device-level source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageLocationKind {
    /// A directory inside an allowed parent.
    Directory,
    /// A ZFS dataset, LVM volume group, or Ceph pool.
    Block,
}

impl StorageLocationKind {
    /// The wire name of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::Block => "block",
        }
    }
}

impl std::str::FromStr for StorageLocationKind {
    type Err = leaf_kernel::error::DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "directory" => Ok(Self::Directory),
            "block" => Ok(Self::Block),
            other => Err(leaf_kernel::error::DomainError::validation(
                "kind",
                format!("unknown location kind `{other}`"),
            )),
        }
    }
}

/// What a storage location is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageLocationPurpose {
    /// Instance root disks.
    InstanceDisks,
    /// Game server data directories.
    GameData,
    /// Backup archives.
    Backups,
    /// Transfer archives.
    Archives,
}

impl StorageLocationPurpose {
    /// The wire name of the purpose.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InstanceDisks => "instance_disks",
            Self::GameData => "game_data",
            Self::Backups => "backups",
            Self::Archives => "archives",
        }
    }
}

impl std::str::FromStr for StorageLocationPurpose {
    type Err = leaf_kernel::error::DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "instance_disks" => Ok(Self::InstanceDisks),
            "game_data" => Ok(Self::GameData),
            "backups" => Ok(Self::Backups),
            "archives" => Ok(Self::Archives),
            other => Err(leaf_kernel::error::DomainError::validation(
                "purpose",
                format!("unknown location purpose `{other}`"),
            )),
        }
    }
}

/// The resource readings in one status snapshot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapshotReadings {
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

/// One instance a node reported, whether or not the panel owns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedInstance {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind (`vm`, `container`, or `game`).
    pub kind: String,
    /// The instance state, including starting and stopping.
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
}

/// One storage pool reported by a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolSnapshot {
    /// The pool name.
    pub name: String,
    /// The pool driver, for example `dir` or `zfs`.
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

/// One storage location reported by a node with its capacity and usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationSnapshot {
    /// The location name.
    pub name: String,
    /// Whether it is a directory or a block source.
    pub kind: StorageLocationKind,
    /// The host directory path for a directory location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The device-level source for a block location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: StorageLocationPurpose,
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

/// The full status snapshot the panel reads on its heartbeat.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusSnapshot {
    /// The node's resource readings.
    pub readings: SnapshotReadings,
    /// Every instance on the node, managed or not.
    pub instances: Vec<ReportedInstance>,
    /// Every storage pool on the node.
    pub pools: Vec<PoolSnapshot>,
    /// Every storage location on the node.
    pub locations: Vec<LocationSnapshot>,
}
