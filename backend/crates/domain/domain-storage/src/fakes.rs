//! In-memory doubles for the storage repository ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::disk::{OrphanedDisk, RaidArray, ServerDisk, SmartReport};
use crate::ids::{OrphanedDiskId, PoolId, StorageServerId, VolumeId};
use crate::pool::StoragePool;
use crate::ports::{DiskRepository, PoolRepository, StorageServerRepository, VolumeRepository};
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
