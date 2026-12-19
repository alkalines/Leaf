//! `PgMountRepository`: mounts and their associations in Postgres.

use async_trait::async_trait;
use db_entities::mount::definition as row;
use domain_mounts::{Mount, MountId, MountRepository};
use leaf_kernel::error::DomainError;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};

use crate::aggregate::{decode, encode};
use crate::error::from_db_err;

/// Stores mounts in Postgres.
#[derive(Debug, Clone)]
pub struct PgMountRepository {
    connection: DatabaseConnection,
}

impl PgMountRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl MountRepository for PgMountRepository {
    async fn create(&self, mount: &Mount) -> Result<(), DomainError> {
        row::ActiveModel {
            id: Set(mount.id().as_uuid()),
            name: Set(mount.name().to_owned()),
            payload: Set(encode(mount)?),
        }
        .insert(&self.connection)
        .await
        .map_err(from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: MountId) -> Result<Option<Mount>, DomainError> {
        let stored = row::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(from_db_err)?;
        stored.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, mount: &Mount) -> Result<(), DomainError> {
        let existing = row::Entity::find_by_id(mount.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(from_db_err)?
            .ok_or_else(|| DomainError::not_found("mount"))?;
        let mut active: row::ActiveModel = existing.into();
        active.name = Set(mount.name().to_owned());
        active.payload = Set(encode(mount)?);
        active.update(&self.connection).await.map_err(from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: MountId) -> Result<(), DomainError> {
        row::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Mount>, DomainError> {
        let rows = row::Entity::find()
            .order_by_asc(row::Column::Name)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}
