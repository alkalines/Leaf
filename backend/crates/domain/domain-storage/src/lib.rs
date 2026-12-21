//! Storage: pools, remote storage servers, volumes, disks, and health.

pub mod data_root;
pub mod disk;
pub mod ids;
pub mod pool;
pub mod pool_binding;
pub mod ports;
pub mod server;
pub mod volume;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use data_root::{
    DataRoot, DataRootHealth, DataRootMigrationStatus, DataRootPurpose, NodeDataRoot,
    RootMigration, RootMigrationState, RootPlacement,
};
pub use disk::{
    OrphanedDisk, RaidArray, RaidStatus, ServerDisk, SmartReport, SmartStatus, StorageOverviewEntry,
};
pub use ids::{OrphanedDiskId, PoolId, StorageServerId, VolumeId};
pub use pool::{PoolCapacity, PoolKind, StoragePool};
pub use pool_binding::{PoolRequest, PoolResult, PoolRootBinding, validate_pool_binding};
pub use ports::{
    DataRootMigrationPort, DiskRepository, PoolExecutor, PoolRepository, StorageServerRepository,
    VolumeRepository,
};
pub use server::{StorageServer, StorageServerKind, StoredCredentials};
pub use volume::{MAX_VOLUMES_PER_SERVER, Volume};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        FakeDataRootMigrationPort, FakePoolExecutor, InMemoryDiskRepository,
        InMemoryPoolRepository, InMemoryStorageServerRepository, InMemoryVolumeRepository,
    };
    use super::ports::{
        DataRootMigrationPort, DiskRepository, PoolExecutor, PoolRepository,
        StorageServerRepository, VolumeRepository, run_data_root_migration_contract,
        run_disk_contract, run_pool_contract, run_pool_executor_contract,
        run_storage_server_contract, run_volume_contract,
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

    #[tokio::test]
    async fn fake_data_root_migration_port_honours_the_contract() {
        run_data_root_migration_contract(|| {
            Arc::new(FakeDataRootMigrationPort::default()) as Arc<dyn DataRootMigrationPort>
        })
        .await;
    }

    #[tokio::test]
    async fn fake_pool_executor_honours_the_contract() {
        run_pool_executor_contract(|| {
            Arc::new(FakePoolExecutor::default()) as Arc<dyn PoolExecutor>
        })
        .await;
    }
}
