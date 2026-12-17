//! `PgSubuserRepository`: the `subusers` table behind the `SubuserRepository`
//! port.

use async_trait::async_trait;
use db_entities::access::subuser;
use domain_access::{Subuser, SubuserId, SubuserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode};

/// Stores subuser assignments in Postgres.
#[derive(Debug, Clone)]
pub struct PgSubuserRepository {
    connection: DatabaseConnection,
}

impl PgSubuserRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl SubuserRepository for PgSubuserRepository {
    async fn create(&self, subuser: &Subuser) -> Result<(), DomainError> {
        subuser::ActiveModel {
            id: Set(subuser.id().as_uuid()),
            server_id: Set(subuser.server_id().as_uuid()),
            user_id: Set(subuser.user_id().as_uuid()),
            payload: Set(encode(subuser)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: SubuserId) -> Result<Option<Subuser>, DomainError> {
        let row = subuser::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn find_by_server_and_user(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<Subuser>, DomainError> {
        let row = subuser::Entity::find()
            .filter(subuser::Column::ServerId.eq(server_id.as_uuid()))
            .filter(subuser::Column::UserId.eq(user_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, subuser: &Subuser) -> Result<(), DomainError> {
        let existing = subuser::Entity::find_by_id(subuser.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let mut active: subuser::ActiveModel = existing.into();
        active.payload = Set(encode(subuser)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: SubuserId) -> Result<(), DomainError> {
        subuser::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Subuser>, DomainError> {
        let rows = subuser::Entity::find()
            .filter(subuser::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<Subuser>, DomainError> {
        let rows = subuser::Entity::find()
            .filter(subuser::Column::UserId.eq(user_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.iter().map(|row| decode(&row.payload)).collect()
    }
}
