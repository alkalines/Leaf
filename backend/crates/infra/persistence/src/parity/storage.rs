//! `Pg` adapters for the storage ports.

use async_trait::async_trait;
use db_entities::parity::storage_server as row_storage_server;
use domain_storage::{
    DiskRepository, OrphanedDisk, OrphanedDiskId, PoolId, PoolRepository, RaidArray, ServerDisk,
    SmartReport, StoragePool, StorageServer, StorageServerId, StorageServerRepository, Volume,
    VolumeId, VolumeRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode, pg_crud_repository};

pg_crud_repository!(
    /// `storage_servers` behind `StorageServerRepository`.
    PgStorageServerRepository,
    StorageServerRepository,
    StorageServer,
    row_storage_server,
    StorageServerId,
    "storage server"
);

/// `storage_pools` behind `PoolRepository`.
#[derive(Debug, Clone)]
pub struct PgPoolRepository {
    connection: DatabaseConnection,
}

impl PgPoolRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl PoolRepository for PgPoolRepository {
    async fn create(&self, pool: &StoragePool) -> Result<(), DomainError> {
        db_entities::parity::storage_pool::ActiveModel {
            id: Set(pool.id().as_uuid()),
            payload: Set(encode(pool)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: PoolId) -> Result<Option<StoragePool>, DomainError> {
        let row = db_entities::parity::storage_pool::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, pool: &StoragePool) -> Result<(), DomainError> {
        let existing = db_entities::parity::storage_pool::Entity::find_by_id(pool.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("pool"))?;
        let mut active: db_entities::parity::storage_pool::ActiveModel = existing.into();
        active.payload = Set(encode(pool)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: PoolId) -> Result<(), DomainError> {
        db_entities::parity::storage_pool::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<StoragePool>, DomainError> {
        let rows = db_entities::parity::storage_pool::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<StoragePool>, DomainError> {
        let rows = db_entities::parity::storage_pool::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let pools: Vec<StoragePool> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        Ok(pools
            .into_iter()
            .filter(|pool| pool.nodes().contains(&node))
            .collect())
    }
}

/// `volumes` behind `VolumeRepository`.
#[derive(Debug, Clone)]
pub struct PgVolumeRepository {
    connection: DatabaseConnection,
}

impl PgVolumeRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl VolumeRepository for PgVolumeRepository {
    async fn create(&self, volume: &Volume) -> Result<(), DomainError> {
        db_entities::parity::volume::ActiveModel {
            id: Set(volume.id().as_uuid()),
            pool_id: Set(volume.pool_id().as_uuid()),
            server_id: Set(volume.server_id().map(|id| id.as_uuid())),
            payload: Set(encode(volume)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: VolumeId) -> Result<Option<Volume>, DomainError> {
        let row = db_entities::parity::volume::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, volume: &Volume) -> Result<(), DomainError> {
        let existing = db_entities::parity::volume::Entity::find_by_id(volume.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("volume"))?;
        let mut active: db_entities::parity::volume::ActiveModel = existing.into();
        active.pool_id = Set(volume.pool_id().as_uuid());
        active.server_id = Set(volume.server_id().map(|id| id.as_uuid()));
        active.payload = Set(encode(volume)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: VolumeId) -> Result<(), DomainError> {
        db_entities::parity::volume::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Volume>, DomainError> {
        let rows = db_entities::parity::volume::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_pool(&self, pool_id: PoolId) -> Result<Vec<Volume>, DomainError> {
        let rows = db_entities::parity::volume::Entity::find()
            .filter(db_entities::parity::volume::Column::PoolId.eq(pool_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Volume>, DomainError> {
        let rows = db_entities::parity::volume::Entity::find()
            .filter(db_entities::parity::volume::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `server_disks`, `orphaned_disks`, `storage_smart_reports`, and
/// `storage_raid_arrays` behind `DiskRepository`.
#[derive(Debug, Clone)]
pub struct PgDiskRepository {
    connection: DatabaseConnection,
}

impl PgDiskRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl DiskRepository for PgDiskRepository {
    async fn record_server_disk(&self, disk: &ServerDisk) -> Result<(), DomainError> {
        db_entities::parity::server_disk::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            server_id: Set(disk.server_id().as_uuid()),
            node_id: Set(disk.node_id().as_uuid()),
            payload: Set(encode(disk)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_server_disks(&self, server_id: ServerId) -> Result<Vec<ServerDisk>, DomainError> {
        let rows = db_entities::parity::server_disk::Entity::find()
            .filter(db_entities::parity::server_disk::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_node_disks(&self, node_id: NodeId) -> Result<Vec<ServerDisk>, DomainError> {
        let rows = db_entities::parity::server_disk::Entity::find()
            .filter(db_entities::parity::server_disk::Column::NodeId.eq(node_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn record_orphan(&self, disk: &OrphanedDisk) -> Result<(), DomainError> {
        db_entities::parity::orphaned_disk::ActiveModel {
            id: Set(disk.id().as_uuid()),
            payload: Set(encode(disk)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_orphan(&self, id: OrphanedDiskId) -> Result<Option<OrphanedDisk>, DomainError> {
        let row = db_entities::parity::orphaned_disk::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn list_orphans(&self) -> Result<Vec<OrphanedDisk>, DomainError> {
        let rows = db_entities::parity::orphaned_disk::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn delete_orphan(&self, id: OrphanedDiskId) -> Result<(), DomainError> {
        db_entities::parity::orphaned_disk::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn record_smart(
        &self,
        node_id: NodeId,
        reports: &[SmartReport],
    ) -> Result<(), DomainError> {
        let existing = db_entities::parity::smart_report::Entity::find()
            .filter(db_entities::parity::smart_report::Column::NodeId.eq(node_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let payload = Set(encode(&reports)?);
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::smart_report::ActiveModel = row.into();
                active.payload = payload;
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::smart_report::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    node_id: Set(node_id.as_uuid()),
                    payload,
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }

        Ok(())
    }

    async fn list_smart(&self, node_id: NodeId) -> Result<Vec<SmartReport>, DomainError> {
        let row = db_entities::parity::smart_report::Entity::find()
            .filter(db_entities::parity::smart_report::Column::NodeId.eq(node_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    async fn record_raid(&self, node_id: NodeId, arrays: &[RaidArray]) -> Result<(), DomainError> {
        let existing = db_entities::parity::raid_array::Entity::find()
            .filter(db_entities::parity::raid_array::Column::NodeId.eq(node_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let payload = Set(encode(&arrays)?);
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::raid_array::ActiveModel = row.into();
                active.payload = payload;
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::raid_array::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    node_id: Set(node_id.as_uuid()),
                    payload,
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }

        Ok(())
    }

    async fn list_raid(&self, node_id: NodeId) -> Result<Vec<RaidArray>, DomainError> {
        let row = db_entities::parity::raid_array::Entity::find()
            .filter(db_entities::parity::raid_array::Column::NodeId.eq(node_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload))
            .transpose()
            .map(Option::unwrap_or_default)
    }
}
