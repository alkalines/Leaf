//! Storage payloads: pools, pool management, volumes, disks and health.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One storage pool as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolInfo {
    /// The pool name.
    pub name: String,
    /// The pool driver, for example `dir` or `zfs`.
    pub kind: String,
    /// Total capacity in bytes, when the provider can measure it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when the provider can measure it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
}

/// Where an Incus storage pool keeps its data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PoolSource {
    /// A directory inside one of the node's allowed parents.
    Directory {
        /// The host directory path.
        path: String,
    },
    /// A ZFS dataset.
    ZfsDataset {
        /// The dataset name.
        dataset: String,
    },
    /// An LVM volume group.
    LvmVolumeGroup {
        /// The volume group name.
        volume_group: String,
    },
    /// A Ceph pool.
    CephPool {
        /// The Ceph pool name.
        pool: String,
    },
}

/// One storage pool with its driver, source and configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolConfig {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's device-level source.
    pub source: PoolSource,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
    /// Total capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when measurable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
}

/// The pools a node holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPoolsResponse {
    /// The pools.
    pub pools: Vec<PoolInfo>,
}

/// Request to create a storage pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePoolRequest {
    /// The new pool's name.
    pub name: String,
    /// The driver to use.
    pub driver: String,
    /// The pool's source.
    pub source: PoolSource,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
}

/// Request to update a storage pool's definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePoolRequest {
    /// The pool to update.
    pub name: String,
    /// A replacement source, when it changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PoolSource>,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
}

/// Request to delete a storage pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletePoolRequest {
    /// The pool to delete.
    pub name: String,
}

/// Request to read one pool's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetPoolConfigRequest {
    /// The pool to read.
    pub name: String,
}

/// One volume as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    /// The volume name.
    pub name: String,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The instance it is attached to, when attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<String>,
}

/// Request to create a custom volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateVolumeRequest {
    /// The pool to create it in.
    pub pool: String,
    /// The volume name.
    pub name: String,
    /// Size in gigabytes.
    pub size_gb: u64,
}

/// Request to delete a custom volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteVolumeRequest {
    /// The pool holding it.
    pub pool: String,
    /// The volume name.
    pub name: String,
}

/// Request to resize a custom volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResizeVolumeRequest {
    /// The pool holding it.
    pub pool: String,
    /// The volume name.
    pub name: String,
    /// New size in gigabytes.
    pub size_gb: u64,
}

/// A volume answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeResponse {
    /// The volume.
    pub volume: VolumeInfo,
}

/// The outcome of growing a server disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskResizeResult {
    /// The new volume size in gigabytes.
    pub volume_size_gb: u64,
    /// Why the filesystem resize failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filesystem_error: Option<String>,
}

/// A disk the node holds that no server owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanedDiskInfo {
    /// The provider's disk id.
    pub id: String,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
}

/// Request to remove an orphaned disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveOrphanedDiskRequest {
    /// The disk id.
    pub id: String,
}

/// SMART health for one physical disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartDiskInfo {
    /// The device path.
    pub device: String,
    /// The health verdict.
    pub health: String,
}

/// One RAID array on the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidArrayInfo {
    /// The device path.
    pub device: String,
    /// The array state.
    pub state: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pool_info_keeps_absent_capacity_absent() {
        let pool = PoolInfo {
            name: "local".to_owned(),
            kind: "dir".to_owned(),
            total_bytes: Some(1024),
            used_bytes: None,
        };
        let encoded = serde_json::to_value(&pool).expect("encoded");
        assert_eq!(encoded["name"], "local");
        assert!(encoded.get("used_bytes").is_none());
        let decoded: PoolInfo = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, pool);
    }

    #[test]
    fn every_pool_source_kind_round_trips() {
        let cases = [
            (
                PoolSource::Directory {
                    path: "/data/pools/leaf".to_owned(),
                },
                json!({ "kind": "directory", "path": "/data/pools/leaf" }),
            ),
            (
                PoolSource::ZfsDataset {
                    dataset: "tank/leaf".to_owned(),
                },
                json!({ "kind": "zfs_dataset", "dataset": "tank/leaf" }),
            ),
            (
                PoolSource::LvmVolumeGroup {
                    volume_group: "vg0".to_owned(),
                },
                json!({ "kind": "lvm_volume_group", "volume_group": "vg0" }),
            ),
            (
                PoolSource::CephPool {
                    pool: "leaf".to_owned(),
                },
                json!({ "kind": "ceph_pool", "pool": "leaf" }),
            ),
        ];
        for (source, expected) in cases {
            assert_eq!(serde_json::to_value(&source).expect("encoded"), expected);
            let decoded: PoolSource = serde_json::from_value(expected).expect("decoded");
            assert_eq!(decoded, source);
        }
    }

    #[test]
    fn a_pool_config_round_trips_with_its_driver_and_source() {
        let config = PoolConfig {
            name: "leaf".to_owned(),
            driver: "dir".to_owned(),
            source: PoolSource::Directory {
                path: "/var/lib/incus/disks/leaf".to_owned(),
            },
            configuration: BTreeMap::from([("size".to_owned(), "100GiB".to_owned())]),
            total_bytes: Some(100),
            used_bytes: Some(10),
        };
        let decoded: PoolConfig =
            serde_json::from_value(serde_json::to_value(&config).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, config);
    }

    #[test]
    fn pool_management_requests_round_trip() {
        let create = CreatePoolRequest {
            name: "leaf".to_owned(),
            driver: "zfs".to_owned(),
            source: PoolSource::ZfsDataset {
                dataset: "tank/leaf".to_owned(),
            },
            configuration: BTreeMap::from([("zfs.pool_name".to_owned(), "tank/leaf".to_owned())]),
        };
        let decoded: CreatePoolRequest =
            serde_json::from_value(serde_json::to_value(&create).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, create);

        let update = UpdatePoolRequest {
            name: "leaf".to_owned(),
            source: None,
            configuration: BTreeMap::from([("size".to_owned(), "200GiB".to_owned())]),
        };
        let encoded = serde_json::to_value(&update).expect("encoded");
        assert!(encoded.get("source").is_none());
        let decoded: UpdatePoolRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, update);
    }

    #[test]
    fn volume_requests_and_responses_round_trip() {
        let response = VolumeResponse {
            volume: VolumeInfo {
                name: "data".to_owned(),
                pool: "leaf".to_owned(),
                size_gb: 10,
                attached_to: Some("leaf-1".to_owned()),
            },
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert_eq!(encoded["volume"]["attached_to"], "leaf-1");
        let decoded: VolumeResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);

        let resize = ResizeVolumeRequest {
            pool: "leaf".to_owned(),
            name: "data".to_owned(),
            size_gb: 20,
        };
        let decoded: ResizeVolumeRequest =
            serde_json::from_value(serde_json::to_value(&resize).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, resize);
    }

    #[test]
    fn disk_and_health_records_round_trip() {
        let resize = DiskResizeResult {
            volume_size_gb: 20,
            filesystem_error: None,
        };
        let encoded = serde_json::to_value(&resize).expect("encoded");
        assert!(encoded.get("filesystem_error").is_none());
        let orphan = OrphanedDiskInfo {
            id: "vol-1".to_owned(),
            pool: "leaf".to_owned(),
            size_gb: 5,
        };
        let decoded: OrphanedDiskInfo =
            serde_json::from_value(serde_json::to_value(&orphan).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, orphan);
        let smart = SmartDiskInfo {
            device: "/dev/sda".to_owned(),
            health: "PASSED".to_owned(),
        };
        let decoded: SmartDiskInfo =
            serde_json::from_value(serde_json::to_value(&smart).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, smart);
        let raid = RaidArrayInfo {
            device: "/dev/md0".to_owned(),
            state: "clean".to_owned(),
        };
        let decoded: RaidArrayInfo =
            serde_json::from_value(serde_json::to_value(&raid).expect("encoded")).expect("decoded");
        assert_eq!(decoded, raid);
    }
}
