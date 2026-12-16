//! Storage: pools, remote storage servers, volumes, disks, and health.

pub mod disk;
pub mod ids;
pub mod pool;
pub mod ports;
pub mod server;
pub mod volume;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use disk::{
    OrphanedDisk, RaidArray, RaidStatus, ServerDisk, SmartReport, SmartStatus, StorageOverviewEntry,
};
pub use ids::{OrphanedDiskId, PoolId, StorageServerId, VolumeId};
pub use pool::{PoolCapacity, PoolKind, StoragePool};
pub use ports::{DiskRepository, PoolRepository, StorageServerRepository, VolumeRepository};
pub use server::{StorageServer, StorageServerKind, StoredCredentials};
pub use volume::{MAX_VOLUMES_PER_SERVER, Volume};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryDiskRepository, InMemoryPoolRepository, InMemoryStorageServerRepository,
        InMemoryVolumeRepository,
    };
    use super::ports::{
        DiskRepository, PoolRepository, StorageServerRepository, VolumeRepository,
        run_disk_contract, run_pool_contract, run_storage_server_contract, run_volume_contract,
    };

    #[tokio::test]
    async fn in_memory_pool_repository_honours_the_contract() {
        run_pool_contract(|| {
            Arc::new(InMemoryPoolRepository::default()) as Arc<dyn PoolRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_storage_server_repository_honours_the_contract() {
        run_storage_server_contract(|| {
            Arc::new(InMemoryStorageServerRepository::default()) as Arc<dyn StorageServerRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_volume_repository_honours_the_contract() {
        run_volume_contract(|| {
            Arc::new(InMemoryVolumeRepository::default()) as Arc<dyn VolumeRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_disk_repository_honours_the_contract() {
        run_disk_contract(|| {
            Arc::new(InMemoryDiskRepository::default()) as Arc<dyn DiskRepository>
        })
        .await;
    }
}
