//! In-memory doubles for the storage repository ports, behind the `fakes` feature.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::data_root::DataRootMigrationStatus;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::disk::{OrphanedDisk, RaidArray, ServerDisk, SmartReport};
use crate::ids::{OrphanedDiskId, PoolId, StorageServerId, VolumeId};
use crate::pool::StoragePool;
use crate::pool_binding::{PoolRequest, PoolResult};
use crate::ports::DataRootMigrationPort;
use crate::ports::{
    DiskRepository, PoolExecutor, PoolRepository, StorageServerRepository, VolumeRepository,
};
use crate::server::StorageServer;
use crate::volume::Volume;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`PoolRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryPoolRepository {
    pools: Mutex<Vec<StoragePool>>,
}

#[async_trait]
impl PoolRepository for InMemoryPoolRepository {
    async fn create(&self, pool: &StoragePool) -> Result<(), DomainError> {
        let mut pools = lock(&self.pools);
        if pools.iter().any(|stored| stored.id() == pool.id()) {
            return Err(DomainError::conflict("pool already exists"));
        }
        pools.push(pool.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: PoolId) -> Result<Option<StoragePool>, DomainError> {
        Ok(lock(&self.pools)
            .iter()
            .find(|pool| pool.id() == id)
            .cloned())
    }

    async fn update(&self, pool: &StoragePool) -> Result<(), DomainError> {
        let mut pools = lock(&self.pools);
        let stored = pools
            .iter_mut()
            .find(|stored| stored.id() == pool.id())
            .ok_or_else(|| DomainError::not_found("pool"))?;
        *stored = pool.clone();
        Ok(())
    }

    async fn delete(&self, id: PoolId) -> Result<(), DomainError> {
        lock(&self.pools).retain(|pool| pool.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<StoragePool>, DomainError> {
        Ok(lock(&self.pools).clone())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<StoragePool>, DomainError> {
        Ok(lock(&self.pools)
            .iter()
            .filter(|pool| pool.nodes().contains(&node))
            .cloned()
            .collect())
    }
}

/// A [`StorageServerRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryStorageServerRepository {
    servers: Mutex<Vec<StorageServer>>,
}

#[async_trait]
impl StorageServerRepository for InMemoryStorageServerRepository {
    async fn create(&self, server: &StorageServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        if servers.iter().any(|stored| stored.id() == server.id()) {
            return Err(DomainError::conflict("storage server already exists"));
        }
        servers.push(server.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: StorageServerId) -> Result<Option<StorageServer>, DomainError> {
        Ok(lock(&self.servers)
            .iter()
            .find(|server| server.id() == id)
            .cloned())
    }

    async fn update(&self, server: &StorageServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        let stored = servers
            .iter_mut()
            .find(|stored| stored.id() == server.id())
            .ok_or_else(|| DomainError::not_found("storage server"))?;
        *stored = server.clone();
        Ok(())
    }

    async fn delete(&self, id: StorageServerId) -> Result<(), DomainError> {
        lock(&self.servers).retain(|server| server.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<StorageServer>, DomainError> {
        Ok(lock(&self.servers).clone())
    }
}

/// A [`VolumeRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryVolumeRepository {
    volumes: Mutex<Vec<Volume>>,
}

#[async_trait]
impl VolumeRepository for InMemoryVolumeRepository {
    async fn create(&self, volume: &Volume) -> Result<(), DomainError> {
        let mut volumes = lock(&self.volumes);
        if volumes.iter().any(|stored| stored.id() == volume.id()) {
            return Err(DomainError::conflict("volume already exists"));
        }
        volumes.push(volume.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: VolumeId) -> Result<Option<Volume>, DomainError> {
        Ok(lock(&self.volumes)
            .iter()
            .find(|volume| volume.id() == id)
            .cloned())
    }

    async fn update(&self, volume: &Volume) -> Result<(), DomainError> {
        let mut volumes = lock(&self.volumes);
        let stored = volumes
            .iter_mut()
            .find(|stored| stored.id() == volume.id())
            .ok_or_else(|| DomainError::not_found("volume"))?;
        *stored = volume.clone();
        Ok(())
    }

    async fn delete(&self, id: VolumeId) -> Result<(), DomainError> {
        lock(&self.volumes).retain(|volume| volume.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Volume>, DomainError> {
        Ok(lock(&self.volumes).clone())
    }

    async fn list_by_pool(&self, pool_id: PoolId) -> Result<Vec<Volume>, DomainError> {
        Ok(lock(&self.volumes)
            .iter()
            .filter(|volume| volume.pool_id() == pool_id)
            .cloned()
            .collect())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Volume>, DomainError> {
        Ok(lock(&self.volumes)
            .iter()
            .filter(|volume| volume.server_id() == Some(server_id))
            .cloned()
            .collect())
    }
}

/// A [`DiskRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDiskRepository {
    disks: Mutex<Vec<ServerDisk>>,
    orphans: Mutex<Vec<OrphanedDisk>>,
    smart: Mutex<Vec<(NodeId, Vec<SmartReport>)>>,
    raid: Mutex<Vec<(NodeId, Vec<RaidArray>)>>,
}

#[async_trait]
impl DiskRepository for InMemoryDiskRepository {
    async fn record_server_disk(&self, disk: &ServerDisk) -> Result<(), DomainError> {
        let mut disks = lock(&self.disks);
        disks.retain(|stored| {
            !(stored.server_id() == disk.server_id() && stored.name() == disk.name())
        });
        disks.push(disk.clone());
        Ok(())
    }

    async fn list_server_disks(&self, server_id: ServerId) -> Result<Vec<ServerDisk>, DomainError> {
        Ok(lock(&self.disks)
            .iter()
            .filter(|disk| disk.server_id() == server_id)
            .cloned()
            .collect())
    }

    async fn list_node_disks(&self, node_id: NodeId) -> Result<Vec<ServerDisk>, DomainError> {
        Ok(lock(&self.disks)
            .iter()
            .filter(|disk| disk.node_id() == node_id)
            .cloned()
            .collect())
    }

    async fn record_orphan(&self, disk: &OrphanedDisk) -> Result<(), DomainError> {
        let mut orphans = lock(&self.orphans);
        if orphans.iter().any(|stored| stored.id() == disk.id()) {
            return Err(DomainError::conflict("orphaned disk already recorded"));
        }
        orphans.push(disk.clone());
        Ok(())
    }

    async fn find_orphan(&self, id: OrphanedDiskId) -> Result<Option<OrphanedDisk>, DomainError> {
        Ok(lock(&self.orphans)
            .iter()
            .find(|disk| disk.id() == id)
            .cloned())
    }

    async fn list_orphans(&self) -> Result<Vec<OrphanedDisk>, DomainError> {
        Ok(lock(&self.orphans).clone())
    }

    async fn delete_orphan(&self, id: OrphanedDiskId) -> Result<(), DomainError> {
        lock(&self.orphans).retain(|disk| disk.id() != id);
        Ok(())
    }

    async fn record_smart(
        &self,
        node_id: NodeId,
        reports: &[SmartReport],
    ) -> Result<(), DomainError> {
        let mut smart = lock(&self.smart);
        smart.retain(|(stored, _)| *stored != node_id);
        smart.push((node_id, reports.to_vec()));
        Ok(())
    }

    async fn list_smart(&self, node_id: NodeId) -> Result<Vec<SmartReport>, DomainError> {
        Ok(lock(&self.smart)
            .iter()
            .find(|(stored, _)| *stored == node_id)
            .map_or_else(Vec::new, |(_, reports)| reports.clone()))
    }

    async fn record_raid(&self, node_id: NodeId, arrays: &[RaidArray]) -> Result<(), DomainError> {
        let mut raid = lock(&self.raid);
        raid.retain(|(stored, _)| *stored != node_id);
        raid.push((node_id, arrays.to_vec()));
        Ok(())
    }

    async fn list_raid(&self, node_id: NodeId) -> Result<Vec<RaidArray>, DomainError> {
        Ok(lock(&self.raid)
            .iter()
            .find(|(stored, _)| *stored == node_id)
            .map_or_else(Vec::new, |(_, arrays)| arrays.clone()))
    }
}

/// One migration started through [`FakeDataRootMigrationPort`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedMigration {
    /// The workload being moved.
    pub workload: String,
    /// The node holding the data.
    pub node_id: NodeId,
    /// The source root.
    pub from_root: String,
    /// The target root.
    pub to_root: String,
}

/// A [`DataRootMigrationPort`] that replays scripted node statuses.
///
/// The default script reports half progress and then verification. A status
/// requested before a migration starts is refused, and an exhausted script
/// reports the node as unavailable so a test can never loop forever.
#[derive(Debug)]
pub struct FakeDataRootMigrationPort {
    inner: Mutex<MigrationState>,
}

#[derive(Debug)]
struct MigrationState {
    started: Vec<StartedMigration>,
    statuses: VecDeque<DataRootMigrationStatus>,
}

impl Default for FakeDataRootMigrationPort {
    fn default() -> Self {
        Self::with_statuses(vec![
            DataRootMigrationStatus::in_progress(50).expect("valid progress"),
            DataRootMigrationStatus::verified(),
        ])
    }
}

impl FakeDataRootMigrationPort {
    /// Creates a port that replays `statuses` in order.
    #[must_use]
    pub fn with_statuses(statuses: Vec<DataRootMigrationStatus>) -> Self {
        Self {
            inner: Mutex::new(MigrationState {
                started: Vec::new(),
                statuses: statuses.into(),
            }),
        }
    }

    /// Queues one more status at the end of the script.
    pub fn push_status(&self, status: DataRootMigrationStatus) {
        lock(&self.inner).statuses.push_back(status);
    }

    /// Every migration started through this port, in call order.
    #[must_use]
    pub fn started(&self) -> Vec<StartedMigration> {
        lock(&self.inner).started.clone()
    }
}

#[async_trait]
impl DataRootMigrationPort for FakeDataRootMigrationPort {
    async fn start_migration(
        &self,
        workload: &str,
        node_id: NodeId,
        from_root: &str,
        to_root: &str,
    ) -> Result<(), DomainError> {
        lock(&self.inner).started.push(StartedMigration {
            workload: workload.to_owned(),
            node_id,
            from_root: from_root.to_owned(),
            to_root: to_root.to_owned(),
        });
        Ok(())
    }

    async fn migration_status(
        &self,
        workload: &str,
        node_id: NodeId,
    ) -> Result<DataRootMigrationStatus, DomainError> {
        let mut state = lock(&self.inner);
        let started = state
            .started
            .iter()
            .any(|migration| migration.workload == workload && migration.node_id == node_id);
        if !started {
            return Err(DomainError::conflict("the migration has not been started"));
        }
        state
            .statuses
            .pop_front()
            .ok_or_else(|| DomainError::unavailable("data root migration status"))
    }
}

/// One pool creation recorded by [`FakePoolExecutor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedPool {
    /// The node the request targeted.
    pub node_id: NodeId,
    /// The forwarded request.
    pub request: PoolRequest,
}

/// One pool removal recorded by [`FakePoolExecutor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedPool {
    /// The node the request targeted.
    pub node_id: NodeId,
    /// The pool name.
    pub name: String,
}

/// A [`PoolExecutor`] that records requests and tracks pools per node.
///
/// Pool names are unique per node, matching the Incus executor: creating a
/// duplicate conflicts and removing an unknown pool is not found. A scripted
/// error makes every matching call fail without touching the tracked pools.
#[derive(Debug)]
pub struct FakePoolExecutor {
    inner: Mutex<PoolExecutorState>,
}

#[derive(Debug, Default)]
struct PoolExecutorState {
    created: Vec<CreatedPool>,
    removed: Vec<RemovedPool>,
    pools: Vec<(NodeId, String)>,
    create_error: Option<DomainError>,
    delete_error: Option<DomainError>,
}

impl Default for FakePoolExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl FakePoolExecutor {
    /// Creates an executor with no scripted failures.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(PoolExecutorState::default()),
        }
    }

    /// Creates an executor whose create calls fail with `error`.
    #[must_use]
    pub fn with_create_error(error: DomainError) -> Self {
        Self {
            inner: Mutex::new(PoolExecutorState {
                create_error: Some(error),
                ..PoolExecutorState::default()
            }),
        }
    }

    /// Creates an executor whose delete calls fail with `error`.
    #[must_use]
    pub fn with_delete_error(error: DomainError) -> Self {
        Self {
            inner: Mutex::new(PoolExecutorState {
                delete_error: Some(error),
                ..PoolExecutorState::default()
            }),
        }
    }

    /// Every pool creation attempt, in call order.
    #[must_use]
    pub fn created(&self) -> Vec<CreatedPool> {
        lock(&self.inner).created.clone()
    }

    /// Every pool removal attempt, in call order.
    #[must_use]
    pub fn removed(&self) -> Vec<RemovedPool> {
        lock(&self.inner).removed.clone()
    }
}

#[async_trait]
impl PoolExecutor for FakePoolExecutor {
    async fn create_pool(
        &self,
        node_id: NodeId,
        request: PoolRequest,
    ) -> Result<PoolResult, DomainError> {
        let mut state = lock(&self.inner);
        state.created.push(CreatedPool {
            node_id,
            request: request.clone(),
        });
        if let Some(error) = state.create_error.clone() {
            return Err(error);
        }
        if state
            .pools
            .iter()
            .any(|(node, name)| *node == node_id && name == request.name())
        {
            return Err(DomainError::conflict("pool already exists"));
        }
        state.pools.push((node_id, request.name().to_owned()));
        PoolResult::new(
            request.name().to_owned(),
            request.driver(),
            request.source().to_owned(),
        )
    }

    async fn delete_pool(&self, node_id: NodeId, name: &str) -> Result<(), DomainError> {
        let mut state = lock(&self.inner);
        state.removed.push(RemovedPool {
            node_id,
            name: name.to_owned(),
        });
        if let Some(error) = state.delete_error.clone() {
            return Err(error);
        }
        let Some(position) = state
            .pools
            .iter()
            .position(|(node, stored)| *node == node_id && stored == name)
        else {
            return Err(DomainError::not_found("pool"));
        };
        state.pools.remove(position);
        Ok(())
    }
}
