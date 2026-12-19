//! `Pg` adapters for the database host and server database ports.

use async_trait::async_trait;
use db_entities::databases::{database_host as row_host, server_database as row_database};
use domain_databases::{
    DatabaseHost, DatabaseHostId, DatabaseHostRepository, ServerDatabase, ServerDatabaseId,
    ServerDatabaseRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode};

/// `database_hosts` behind `DatabaseHostRepository`.
#[derive(Debug, Clone)]
pub struct PgDatabaseHostRepository {
    connection: DatabaseConnection,
}

impl PgDatabaseHostRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl DatabaseHostRepository for PgDatabaseHostRepository {
    async fn create(&self, host: &DatabaseHost) -> Result<(), DomainError> {
        row_host::ActiveModel {
            id: Set(host.id().as_uuid()),
            name: Set(host.name().to_owned()),
            payload: Set(encode(host)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: DatabaseHostId) -> Result<Option<DatabaseHost>, DomainError> {
        let row = row_host::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, host: &DatabaseHost) -> Result<(), DomainError> {
        let existing = row_host::Entity::find_by_id(host.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("database host"))?;
        let mut active: row_host::ActiveModel = existing.into();
        active.name = Set(host.name().to_owned());
        active.payload = Set(encode(host)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: DatabaseHostId) -> Result<(), DomainError> {
        row_host::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DatabaseHost>, DomainError> {
        let rows = row_host::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `server_databases` behind `ServerDatabaseRepository`.
#[derive(Debug, Clone)]
pub struct PgServerDatabaseRepository {
    connection: DatabaseConnection,
}

impl PgServerDatabaseRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ServerDatabaseRepository for PgServerDatabaseRepository {
    async fn create(&self, database: &ServerDatabase) -> Result<(), DomainError> {
        row_database::ActiveModel {
            id: Set(database.id().as_uuid()),
            server_id: Set(database.server_id().as_uuid()),
            host_id: Set(database.host_id().as_uuid()),
            payload: Set(encode(database)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: ServerDatabaseId,
    ) -> Result<Option<ServerDatabase>, DomainError> {
        let row = row_database::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, database: &ServerDatabase) -> Result<(), DomainError> {
        let existing = row_database::Entity::find_by_id(database.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("database"))?;
        let mut active: row_database::ActiveModel = existing.into();
        active.server_id = Set(database.server_id().as_uuid());
        active.host_id = Set(database.host_id().as_uuid());
        active.payload = Set(encode(database)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: ServerDatabaseId) -> Result<(), DomainError> {
        row_database::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<ServerDatabase>, DomainError> {
        let rows = row_database::Entity::find()
            .filter(row_database::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_host(
        &self,
        host_id: DatabaseHostId,
    ) -> Result<Vec<ServerDatabase>, DomainError> {
        let rows = row_database::Entity::find()
            .filter(row_database::Column::HostId.eq(host_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}
