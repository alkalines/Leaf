//! `Pg` adapters for the access ports: roles, role assignments, and subusers.

use async_trait::async_trait;
use db_entities::access::{role, role_assignment, subuser};
use domain_access::{Role, RoleId, RoleRepository, Subuser, SubuserId, SubuserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::aggregate::{decode, encode};

/// Stores roles and their assignments in Postgres.
#[derive(Debug, Clone)]
pub struct PgRoleRepository {
    connection: DatabaseConnection,
}

impl PgRoleRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl RoleRepository for PgRoleRepository {
    async fn create(&self, role: &Role) -> Result<(), DomainError> {
        role::ActiveModel {
            id: Set(role.id().as_uuid()),
            name: Set(role.name().to_owned()),
            payload: Set(encode(role)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: RoleId) -> Result<Option<Role>, DomainError> {
        let row = role::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError> {
        let row = role::Entity::find()
            .filter(role::Column::Name.eq(name))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, role: &Role) -> Result<(), DomainError> {
        let existing = role::Entity::find_by_id(role.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("role"))?;
        let mut active: role::ActiveModel = existing.into();
        active.name = Set(role.name().to_owned());
        active.payload = Set(encode(role)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: RoleId) -> Result<(), DomainError> {
        role_assignment::Entity::delete_many()
            .filter(role_assignment::Column::RoleId.eq(id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        role::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Role>, DomainError> {
        let rows = role::Entity::find()
            .order_by_asc(role::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.iter().map(|row| decode(&row.payload)).collect()
    }

    async fn assign_roles(&self, user_id: UserId, role_ids: &[RoleId]) -> Result<(), DomainError> {
        role_assignment::Entity::delete_many()
            .filter(role_assignment::Column::UserId.eq(user_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for role_id in role_ids {
            role_assignment::ActiveModel {
                user_id: Set(user_id.as_uuid()),
                role_id: Set(role_id.as_uuid()),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }

    async fn roles_for_user(&self, user_id: UserId) -> Result<Vec<Role>, DomainError> {
        let assignments = role_assignment::Entity::find()
            .filter(role_assignment::Column::UserId.eq(user_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut roles: Vec<Role> = Vec::with_capacity(assignments.len());
        for assignment in assignments {
            if let Some(row) = role::Entity::find_by_id(assignment.role_id)
                .one(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?
            {
                roles.push(decode(&row.payload)?);
            }
        }
        roles.sort_by(|a, b| a.name().cmp(b.name()));
        Ok(roles)
    }

    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError> {
        let rows = role_assignment::Entity::find()
            .filter(role_assignment::Column::RoleId.eq(role_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| UserId::from_uuid(row.user_id))
            .collect())
    }
}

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
