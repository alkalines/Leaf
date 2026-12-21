//! Storage repository ports and their contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::data_root::DataRootMigrationStatus;
use crate::disk::{OrphanedDisk, RaidArray, ServerDisk, SmartReport};
use crate::ids::{OrphanedDiskId, PoolId, StorageServerId, VolumeId};
use crate::pool::{PoolCapacity, PoolKind, StoragePool};
use crate::pool_binding::{PoolRequest, PoolResult};
use crate::server::{StorageServer, StorageServerKind};
use crate::volume::Volume;

/// Storage for [`StoragePool`] records.
#[async_trait]
pub trait PoolRepository: Send + Sync {
    /// Store a new pool.
    async fn create(&self, pool: &StoragePool) -> Result<(), DomainError>;

    /// Find a pool by identifier.
    async fn find_by_id(&self, id: PoolId) -> Result<Option<StoragePool>, DomainError>;

    /// Replace the stored record of an existing pool.
    async fn update(&self, pool: &StoragePool) -> Result<(), DomainError>;

    /// Remove a pool.
    async fn delete(&self, id: PoolId) -> Result<(), DomainError>;

    /// Every pool.
    async fn list(&self) -> Result<Vec<StoragePool>, DomainError>;

    /// Pools associated with a node.
    async fn list_by_node(&self, node: NodeId) -> Result<Vec<StoragePool>, DomainError>;
}

/// Storage for [`StorageServer`] records.
#[async_trait]
pub trait StorageServerRepository: Send + Sync {
    /// Store a new storage server.
    async fn create(&self, server: &StorageServer) -> Result<(), DomainError>;

    /// Find a storage server by identifier.
    async fn find_by_id(&self, id: StorageServerId) -> Result<Option<StorageServer>, DomainError>;

    /// Replace the stored record of an existing storage server.
    async fn update(&self, server: &StorageServer) -> Result<(), DomainError>;

    /// Remove a storage server.
    async fn delete(&self, id: StorageServerId) -> Result<(), DomainError>;

    /// Every storage server.
    async fn list(&self) -> Result<Vec<StorageServer>, DomainError>;
}

/// Storage for [`Volume`] records.
#[async_trait]
pub trait VolumeRepository: Send + Sync {
    /// Store a new volume.
    async fn create(&self, volume: &Volume) -> Result<(), DomainError>;

    /// Find a volume by identifier.
    async fn find_by_id(&self, id: VolumeId) -> Result<Option<Volume>, DomainError>;

    /// Replace the stored record of an existing volume.
    async fn update(&self, volume: &Volume) -> Result<(), DomainError>;

    /// Remove a volume.
    async fn delete(&self, id: VolumeId) -> Result<(), DomainError>;

    /// Every volume.
    async fn list(&self) -> Result<Vec<Volume>, DomainError>;

    /// Volumes in a pool.
    async fn list_by_pool(&self, pool_id: PoolId) -> Result<Vec<Volume>, DomainError>;

    /// Volumes attached to a server.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Volume>, DomainError>;
}

/// Storage for orphaned disks, server disks, and health reports.
#[async_trait]
pub trait DiskRepository: Send + Sync {
    /// Record a server disk.
    async fn record_server_disk(&self, disk: &ServerDisk) -> Result<(), DomainError>;

    /// Disks attached to a server.
    async fn list_server_disks(&self, server_id: ServerId) -> Result<Vec<ServerDisk>, DomainError>;

    /// Disks on a node.
    async fn list_node_disks(&self, node_id: NodeId) -> Result<Vec<ServerDisk>, DomainError>;

    /// Record an orphaned disk reported by a node.
    async fn record_orphan(&self, disk: &OrphanedDisk) -> Result<(), DomainError>;

    /// Find an orphaned disk.
    async fn find_orphan(&self, id: OrphanedDiskId) -> Result<Option<OrphanedDisk>, DomainError>;

    /// Every orphaned disk.
    async fn list_orphans(&self) -> Result<Vec<OrphanedDisk>, DomainError>;

    /// Remove an orphaned disk record.
    async fn delete_orphan(&self, id: OrphanedDiskId) -> Result<(), DomainError>;

    /// Store SMART reports for a node.
    async fn record_smart(
        &self,
        node_id: NodeId,
        reports: &[SmartReport],
    ) -> Result<(), DomainError>;

    /// SMART reports for a node.
    async fn list_smart(&self, node_id: NodeId) -> Result<Vec<SmartReport>, DomainError>;

    /// Store RAID arrays for a node.
    async fn record_raid(&self, node_id: NodeId, arrays: &[RaidArray]) -> Result<(), DomainError>;

    /// RAID arrays for a node.
    async fn list_raid(&self, node_id: NodeId) -> Result<Vec<RaidArray>, DomainError>;
}

/// Drives moving a workload's data between data roots on a node.
///
/// The node keeps the source copy intact until the panel commits the new
/// placement after [`DataRootMigrationStatus::Verified`].
#[async_trait]
pub trait DataRootMigrationPort: Send + Sync {
    /// Starts copying the workload's data to `to_root`; the source copy stays
    /// intact.
    async fn start_migration(
        &self,
        workload: &str,
        node_id: NodeId,
        from_root: &str,
        to_root: &str,
    ) -> Result<(), DomainError>;

    /// Reports progress and verification for the workload's migration.
    async fn migration_status(
        &self,
        workload: &str,
        node_id: NodeId,
    ) -> Result<DataRootMigrationStatus, DomainError>;
}

/// Applies storage pool creation and removal on a node.
///
/// The panel service depends only on this port; the node-side adapter maps
/// each request onto the Incus executor.
#[async_trait]
pub trait PoolExecutor: Send + Sync {
    /// Creates a pool bound to a data root on `node_id`.
    ///
    /// Returns [`DomainError::Unsupported`] when the node cannot apply the
    /// change without a restart and [`DomainError::Unavailable`] when the
    /// executor is unreachable.
    async fn create_pool(
        &self,
        node_id: NodeId,
        request: PoolRequest,
    ) -> Result<PoolResult, DomainError>;

    /// Removes the named pool from `node_id`.
    ///
    /// Returns [`DomainError::NotFound`] when the node has no such pool.
    async fn delete_pool(&self, node_id: NodeId, name: &str) -> Result<(), DomainError>;
}

/// Run the [`PoolRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_pool_contract(build: impl Fn() -> Arc<dyn PoolRepository>) {
    let repository = build();
    let mut pool = StoragePool::new(
        PoolId::new(),
        "local".to_owned(),
        PoolKind::File,
        "/var/lib/leaf/pools/local".to_owned(),
    )
    .expect("valid pool");
    let node = NodeId::new();
    pool.add_node(node);
    pool.report_capacity(PoolCapacity::known(1000, 250));
    repository.create(&pool).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(pool.id()).await.expect("lookup"),
        Some(pool.clone())
    );
    assert_eq!(
        repository.list_by_node(node).await.expect("list"),
        vec![pool.clone()]
    );

    let mut updated = pool.clone();
    updated
        .edit("fast-local".to_owned(), "/mnt/fast".to_owned())
        .expect("edit");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(pool.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(pool.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`StorageServerRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_storage_server_contract(build: impl Fn() -> Arc<dyn StorageServerRepository>) {
    let repository = build();
    let server = StorageServer::new(
        StorageServerId::new(),
        "nas".to_owned(),
        StorageServerKind::Ssh,
        "10.0.0.5".to_owned(),
    )
    .expect("valid");
    repository.create(&server).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        Some(server.clone())
    );

    let mut updated = server.clone();
    updated.add_node(NodeId::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository
        .delete(server.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`VolumeRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_volume_contract(build: impl Fn() -> Arc<dyn VolumeRepository>) {
    let repository = build();
    let pool = PoolId::new();
    let mut volume = Volume::new(
        VolumeId::new(),
        "data".to_owned(),
        20,
        pool,
        "qcow2".to_owned(),
    )
    .expect("valid volume");
    repository.create(&volume).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(volume.id()).await.expect("lookup"),
        Some(volume.clone())
    );
    assert_eq!(
        repository.list_by_pool(pool).await.expect("list"),
        vec![volume.clone()]
    );

    let server = ServerId::new();
    volume.attach(server, 0).expect("attach");
    repository.update(&volume).await.expect("update succeeds");
    assert_eq!(
        repository.list_by_server(server).await.expect("list"),
        vec![volume.clone()]
    );

    repository
        .delete(volume.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(volume.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`DiskRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_disk_contract(build: impl Fn() -> Arc<dyn DiskRepository>) {
    let repository = build();
    let node = NodeId::new();
    let pool = PoolId::new();
    let server = ServerId::new();

    let disk = ServerDisk::new(
        server,
        node,
        pool,
        "root".to_owned(),
        20,
        "qcow2".to_owned(),
    );
    repository
        .record_server_disk(&disk)
        .await
        .expect("record succeeds");
    assert_eq!(
        repository.list_server_disks(server).await.expect("list"),
        vec![disk.clone()]
    );
    assert_eq!(
        repository.list_node_disks(node).await.expect("list"),
        vec![disk]
    );

    let orphan = OrphanedDisk::new(
        OrphanedDiskId::new(),
        node,
        pool,
        "stale-disk".to_owned(),
        5,
        "raw".to_owned(),
    )
    .expect("valid orphan");
    repository
        .record_orphan(&orphan)
        .await
        .expect("record succeeds");
    assert_eq!(
        repository.find_orphan(orphan.id()).await.expect("lookup"),
        Some(orphan.clone())
    );
    assert_eq!(
        repository.list_orphans().await.expect("list"),
        vec![orphan.clone()]
    );
    repository
        .delete_orphan(orphan.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_orphan(orphan.id()).await.expect("lookup"),
        None
    );

    let reports = vec![SmartReport::new(
        "/dev/sda".to_owned(),
        crate::disk::SmartStatus::Healthy,
    )];
    repository
        .record_smart(node, &reports)
        .await
        .expect("record succeeds");
    assert_eq!(repository.list_smart(node).await.expect("list"), reports);

    let arrays = vec![RaidArray::new(
        "md0".to_owned(),
        "raid1".to_owned(),
        crate::disk::RaidStatus::Healthy,
    )];
    repository
        .record_raid(node, &arrays)
        .await
        .expect("record succeeds");
    assert_eq!(repository.list_raid(node).await.expect("list"), arrays);
}

/// Run the [`DataRootMigrationPort`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_data_root_migration_contract(build: impl Fn() -> Arc<dyn DataRootMigrationPort>) {
    let port = build();
    let workload = "workload-1";
    let node = NodeId::new();

    assert!(
        port.migration_status(workload, node).await.is_err(),
        "status before start is refused"
    );
    port.start_migration(workload, node, "volumes", "fast")
        .await
        .expect("migration starts");

    let mut previous = 0;
    let mut terminal = false;
    for _ in 0..100 {
        match port
            .migration_status(workload, node)
            .await
            .expect("status reported")
        {
            DataRootMigrationStatus::InProgress { progress_percent } => {
                assert!(progress_percent <= 100);
                assert!(progress_percent >= previous, "progress must not regress");
                previous = progress_percent;
            }
            DataRootMigrationStatus::Verified => {
                terminal = true;
                break;
            }
            DataRootMigrationStatus::Failed { reason } => {
                assert_ne!(reason.trim(), "");
                terminal = true;
                break;
            }
        }
    }
    assert!(terminal, "the migration reaches a terminal state");
}

/// Run the [`PoolExecutor`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_pool_executor_contract(build: impl Fn() -> Arc<dyn PoolExecutor>) {
    let executor = build();
    let node = NodeId::new();
    let other_node = NodeId::new();
    let request = PoolRequest::new("local", PoolKind::File, "volumes", "/srv/leaf/volumes")
        .expect("valid request");

    let created = executor
        .create_pool(node, request.clone())
        .await
        .expect("create succeeds");
    assert_eq!(created.name(), "local");
    assert_eq!(created.driver(), PoolKind::File);
    assert_eq!(created.source(), "/srv/leaf/volumes");

    let duplicate = executor
        .create_pool(node, request.clone())
        .await
        .expect_err("a pool name is unique on its node");
    assert!(matches!(duplicate, DomainError::Conflict(_)), "{duplicate}");

    executor
        .create_pool(other_node, request)
        .await
        .expect("another node may use the same pool name");

    executor
        .delete_pool(node, "local")
        .await
        .expect("delete succeeds");
    let missing = executor
        .delete_pool(node, "local")
        .await
        .expect_err("an unknown pool is refused");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}
