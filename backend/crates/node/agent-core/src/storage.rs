//! Storage operations: pools, volumes, disk resizing, orphans, and health.
//!
//! Capacity that a provider cannot report stays `None` rather than a guessed
//! number, matching the storage spec's rule for unknown pool capacity.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::ExternalId;

/// One storage pool as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolInfo {
    /// The pool name.
    pub name: String,
    /// The pool type (`file`, `lvm`, `zfs`, `ceph`, ...).
    pub kind: String,
    /// The pool's source text, when it has one.
    pub source: Option<String>,
    /// Total capacity in bytes, when known.
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when known.
    pub used_bytes: Option<u64>,
    /// Pool configuration keys and values.
    pub configuration: BTreeMap<String, String>,
}

/// Where an Incus storage pool keeps its data.
#[derive(Debug, Clone, PartialEq, Eq)]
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

impl PoolSource {
    /// Classify a source text by the pool driver.
    #[must_use]
    pub fn from_driver(driver: &str, source: impl Into<String>) -> Self {
        let source = source.into();
        match driver {
            "zfs" => Self::ZfsDataset { dataset: source },
            "lvm" | "lvmcluster" => Self::LvmVolumeGroup {
                volume_group: source,
            },
            "ceph" => Self::CephPool { pool: source },
            _ => Self::Directory { path: source },
        }
    }

    /// The source text the driver names.
    #[must_use]
    pub fn source_text(&self) -> &str {
        match self {
            Self::Directory { path } => path,
            Self::ZfsDataset { dataset } => dataset,
            Self::LvmVolumeGroup { volume_group } => volume_group,
            Self::CephPool { pool } => pool,
        }
    }
}

/// One storage pool with its driver, source and configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolConfig {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's device-level source, when it has one.
    pub source: Option<PoolSource>,
    /// Pool configuration keys and values.
    pub configuration: BTreeMap<String, String>,
    /// Total capacity in bytes, when known.
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when known.
    pub used_bytes: Option<u64>,
}

impl PoolConfig {
    /// The configuration document a create or update sends, with the source
    /// under the driver's `source` key.
    #[must_use]
    pub fn request_configuration(&self) -> BTreeMap<String, String> {
        let mut configuration = self.configuration.clone();
        if let Some(source) = &self.source {
            configuration.insert("source".to_owned(), source.source_text().to_owned());
        }
        configuration
    }
}
/// One volume as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    /// The volume name.
    pub name: String,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The instance it is attached to, when attached.
    pub attached_to: Option<ExternalId>,
}

/// The outcome of growing a server disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskResizeResult {
    /// The volume size after the grow, in gigabytes.
    pub volume_size_gb: u64,
    /// Why the filesystem resize failed, when the volume grew but the
    /// filesystem did not.
    pub filesystem_error: Option<String>,
}

/// A disk the node holds that no server owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanedDiskInfo {
    /// The provider's identifier for the disk.
    pub id: ExternalId,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
}

/// SMART health for one physical disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartDiskInfo {
    /// The device path or identifier.
    pub device: String,
    /// The reported health (`passed`, `failing`, ...).
    pub health: String,
}

/// One RAID array on the node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaidArrayInfo {
    /// The array device.
    pub device: String,
    /// The reported state (`clean`, `degraded`, ...).
    pub state: String,
}

/// Storage operations a provider may serve.
#[async_trait]
pub trait StorageProvider: Send + Sync {
    /// Whether this provider serves storage operations.
    fn supports_storage(&self) -> bool {
        false
    }

    /// List the node's storage pools.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        Err(DomainError::unsupported("storage pools"))
    }

    /// Read one pool's driver, source and configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// pool management, [`DomainError::NotFound`] for an unknown pool, or the
    /// provider's refusal with its reason.
    async fn pool_config(&self, _name: &str) -> Result<PoolConfig, DomainError> {
        Err(DomainError::unsupported("pool configuration"))
    }

    /// Create a storage pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// pool management, [`DomainError::Validation`] for an invalid definition,
    /// [`DomainError::Conflict`] for an existing pool, or the provider's
    /// refusal with its reason.
    async fn create_pool(&self, _pool: &PoolConfig) -> Result<PoolConfig, DomainError> {
        Err(DomainError::unsupported("pool create"))
    }

    /// Update a storage pool's configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// pool management, [`DomainError::NotFound`] for an unknown pool, or the
    /// provider's refusal with its reason.
    async fn update_pool(&self, _pool: &PoolConfig) -> Result<PoolConfig, DomainError> {
        Err(DomainError::unsupported("pool update"))
    }

    /// Delete a storage pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// pool management, [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Conflict`] when the pool still holds volumes, or the
    /// provider's refusal with its reason.
    async fn delete_pool(&self, _name: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("pool delete"))
    }

    /// Create a volume in a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn create_volume(
        &self,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("volume create"))
    }

    /// Delete a volume from a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn delete_volume(&self, _pool: &str, _name: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("volume delete"))
    }

    /// Grow a volume to `size_gb`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn resize_volume(
        &self,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("volume resize"))
    }

    /// Grow an instance's disk, optionally resizing its filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn resize_disk(
        &self,
        _id: &ExternalId,
        _disk: &str,
        _size_gb: u64,
        _resize_filesystem: bool,
    ) -> Result<DiskResizeResult, DomainError> {
        Err(DomainError::unsupported("disk resize"))
    }

    /// List disks the node holds that no server owns.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn list_orphaned_disks(&self) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        Err(DomainError::unsupported("orphaned disks"))
    }

    /// Remove an orphaned disk.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn remove_orphaned_disk(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("orphaned disk removal"))
    }

    /// Report SMART health for the node's physical disks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn list_smart(&self) -> Result<Vec<SmartDiskInfo>, DomainError> {
        Err(DomainError::unsupported("smart health"))
    }

    /// Report the node's RAID arrays.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// storage, or the provider's own failure.
    async fn list_raid(&self) -> Result<Vec<RaidArrayInfo>, DomainError> {
        Err(DomainError::unsupported("raid health"))
    }
}

/// Run the [`StorageProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_storage_contract(build: impl Fn() -> Arc<dyn StorageProvider>) {
    let provider = build();

    if !provider.supports_storage() {
        let error = provider
            .list_pools()
            .await
            .expect_err("an unsupported provider refuses pool listing");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
        return;
    }

    let pools = provider
        .list_pools()
        .await
        .expect("a supporting provider lists pools");
    for pool in &pools {
        assert_ne!(pool.name, "");
        if let (Some(total), Some(used)) = (pool.total_bytes, pool.used_bytes) {
            assert!(used <= total, "used exceeds total for {}", pool.name);
        }
    }

    let volume = provider
        .create_volume("contract", "contract-vol", 5)
        .await
        .expect("a supporting provider creates a volume");
    assert_eq!(volume.name, "contract-vol");
    assert_eq!(volume.size_gb, 5);

    let grown = provider
        .resize_volume("contract", "contract-vol", 10)
        .await
        .expect("a supporting provider resizes a volume");
    assert_eq!(grown.size_gb, 10);

    provider
        .delete_volume("contract", "contract-vol")
        .await
        .expect("a supporting provider deletes a volume");
}
