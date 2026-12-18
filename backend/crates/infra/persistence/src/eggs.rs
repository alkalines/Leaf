//! `Pg` adapters for the egg ports.

use async_trait::async_trait;
use db_entities::eggs::{
    egg as row_egg, egg_catalog_cache as row_catalog_cache, egg_variable as row_variable,
};
use db_entities::server as row_server;
use domain_eggs::{
    CachedCatalog, Egg, EggCatalogCache, EggRepository, EggUsage, EggVariable,
    EggVariableRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    Set,
};

use crate::aggregate::{decode, encode};

/// `eggs` behind `EggRepository`.
#[derive(Debug, Clone)]
pub struct PgEggRepository {
    connection: DatabaseConnection,
}

impl PgEggRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EggRepository for PgEggRepository {
    async fn create(&self, egg: &Egg) -> Result<(), DomainError> {
        row_egg::ActiveModel {
            id: Set(egg.id().as_uuid()),
            payload: Set(encode(egg)?),
            identifier: Set(egg.identifier().to_owned()),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: EggId) -> Result<Option<Egg>, DomainError> {
        let row = row_egg::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn find_by_identifier(&self, identifier: &str) -> Result<Option<Egg>, DomainError> {
        let row = row_egg::Entity::find()
            .filter(row_egg::Column::Identifier.eq(identifier))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, egg: &Egg) -> Result<(), DomainError> {
        let existing = row_egg::Entity::find_by_id(egg.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("egg"))?;
        let mut active: row_egg::ActiveModel = existing.into();
        active.payload = Set(encode(egg)?);
        active.identifier = Set(egg.identifier().to_owned());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: EggId) -> Result<(), DomainError> {
        row_egg::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Egg>, DomainError> {
        let rows = row_egg::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `egg_variables` behind `EggVariableRepository`.
#[derive(Debug, Clone)]
pub struct PgEggVariableRepository {
    connection: DatabaseConnection,
}

impl PgEggVariableRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EggVariableRepository for PgEggVariableRepository {
    async fn create(&self, variable: &EggVariable) -> Result<(), DomainError> {
        row_variable::ActiveModel {
            id: Set(variable.id().as_uuid()),
            egg_id: Set(variable.egg_id().as_uuid()),
            payload: Set(encode(variable)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<Option<EggVariable>, DomainError> {
        let row = row_variable::Entity::find()
            .filter(row_variable::Column::Id.eq(id.as_uuid()))
            .filter(row_variable::Column::EggId.eq(egg_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn find_by_env(
        &self,
        egg_id: EggId,
        env_variable: &str,
    ) -> Result<Option<EggVariable>, DomainError> {
        Ok(self
            .list_by_egg(egg_id)
            .await?
            .into_iter()
            .find(|variable| variable.env_variable() == env_variable))
    }

    async fn update(&self, variable: &EggVariable) -> Result<(), DomainError> {
        let existing = row_variable::Entity::find()
            .filter(row_variable::Column::Id.eq(variable.id().as_uuid()))
            .filter(row_variable::Column::EggId.eq(variable.egg_id().as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("variable"))?;
        let mut active: row_variable::ActiveModel = existing.into();
        active.payload = Set(encode(variable)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, egg_id: EggId, id: EggVariableId) -> Result<(), DomainError> {
        row_variable::Entity::delete_many()
            .filter(row_variable::Column::Id.eq(id.as_uuid()))
            .filter(row_variable::Column::EggId.eq(egg_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete_by_egg(&self, egg_id: EggId) -> Result<(), DomainError> {
        row_variable::Entity::delete_many()
            .filter(row_variable::Column::EggId.eq(egg_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_egg(&self, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError> {
        let rows = row_variable::Entity::find()
            .filter(row_variable::Column::EggId.eq(egg_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `servers.egg_id` behind `EggUsage`.
#[derive(Debug, Clone)]
pub struct PgEggUsage {
    connection: DatabaseConnection,
}

impl PgEggUsage {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EggUsage for PgEggUsage {
    async fn servers_using(&self, egg_id: EggId) -> Result<u64, DomainError> {
        row_server::Entity::find()
            .filter(row_server::Column::EggId.eq(egg_id.as_uuid()))
            .count(&self.connection)
            .await
            .map_err(crate::error::from_db_err)
    }
}

/// The key under which the single catalog cache row lives.
const CATALOG_CACHE_KEY: &str = "catalog";

/// `egg_catalog_cache` behind `EggCatalogCache`.
#[derive(Debug, Clone)]
pub struct PgEggCatalogCache {
    connection: DatabaseConnection,
}

impl PgEggCatalogCache {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EggCatalogCache for PgEggCatalogCache {
    async fn load(&self) -> Result<Option<CachedCatalog>, DomainError> {
        let row = row_catalog_cache::Entity::find_by_id(CATALOG_CACHE_KEY.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn store(&self, catalog: &CachedCatalog) -> Result<(), DomainError> {
        row_catalog_cache::Entity::insert(row_catalog_cache::ActiveModel {
            key: Set(CATALOG_CACHE_KEY.to_owned()),
            payload: Set(encode(catalog)?),
        })
        .on_conflict(
            OnConflict::column(row_catalog_cache::Column::Key)
                .update_column(row_catalog_cache::Column::Payload)
                .to_owned(),
        )
        .exec(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }
}
