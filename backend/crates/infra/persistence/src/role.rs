//! `PgRoleRepository`: the `roles` and `role_assignments` tables behind the
//! `RoleRepository` port.

use std::collections::BTreeSet;

use async_trait::async_trait;
use db_entities::role::{assignment, role};
use domain_access::{Permission, ROOT_ADMIN_ROLE_NAME, Role, RoleRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use uuid::Uuid;

/// Stores roles and their user assignments.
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
    async fn create(&self, record: &Role) -> Result<(), DomainError> {
        role::ActiveModel {
            id: Set(record.id().as_uuid()),
            name: Set(record.name().to_owned()),
            permissions: Set(permissions_json(record)),
            node_ids: Set(node_ids_json(record.node_ids())),
            built_in: Set(record.is_built_in()),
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

        row.map(to_domain).transpose()
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError> {
        let row = role::Entity::find()
            .filter(role::Column::Name.eq(name))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, record: &Role) -> Result<(), DomainError> {
        let existing = role::Entity::find_by_id(record.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("role"))?;

        let mut active: role::ActiveModel = existing.into();
        active.name = Set(record.name().to_owned());
        active.permissions = Set(permissions_json(record));
        active.node_ids = Set(node_ids_json(record.node_ids()));
        active.built_in = Set(record.is_built_in());

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: RoleId) -> Result<(), DomainError> {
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

        rows.into_iter().map(to_domain).collect()
    }

    async fn assign(&self, user_id: UserId, role_id: RoleId) -> Result<(), DomainError> {
        let existing = assignment::Entity::find()
            .filter(assignment::Column::UserId.eq(user_id.as_uuid()))
            .filter(assignment::Column::RoleId.eq(role_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        if existing.is_some() {
            return Ok(());
        }

        assignment::ActiveModel {
            id: Set(Uuid::now_v7()),
            user_id: Set(user_id.as_uuid()),
            role_id: Set(role_id.as_uuid()),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn unassign(&self, user_id: UserId, role_id: RoleId) -> Result<bool, DomainError> {
        let affected = assignment::Entity::delete_many()
            .filter(assignment::Column::UserId.eq(user_id.as_uuid()))
            .filter(assignment::Column::RoleId.eq(role_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected > 0)
    }

    async fn roles_of(&self, user_id: UserId) -> Result<Vec<Role>, DomainError> {
        let assignments = assignment::Entity::find()
            .filter(assignment::Column::UserId.eq(user_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let role_ids: Vec<Uuid> = assignments.into_iter().map(|row| row.role_id).collect();

        let rows = role::Entity::find()
            .filter(role::Column::Id.is_in(role_ids))
            .order_by_asc(role::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError> {
        let rows = assignment::Entity::find()
            .filter(assignment::Column::RoleId.eq(role_id.as_uuid()))
            .order_by_asc(assignment::Column::UserId)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(rows
            .into_iter()
            .map(|row| UserId::from_uuid(row.user_id))
            .collect())
    }

    async fn assignment_count(&self, role_id: RoleId) -> Result<u64, DomainError> {
        let count = assignment::Entity::find()
            .filter(assignment::Column::RoleId.eq(role_id.as_uuid()))
            .count(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(count)
    }
}

fn permissions_json(role: &Role) -> serde_json::Value {
    serde_json::to_value(role.permission_names()).unwrap_or_default()
}

fn node_ids_json(node_ids: Option<&BTreeSet<NodeId>>) -> Option<serde_json::Value> {
    node_ids.map(|ids| {
        serde_json::to_value(ids.iter().map(ToString::to_string).collect::<Vec<String>>())
            .unwrap_or_default()
    })
}

fn to_domain(row: role::Model) -> Result<Role, DomainError> {
    let names: Vec<String> = serde_json::from_value(row.permissions.clone()).unwrap_or_default();
    let permissions: BTreeSet<Permission> =
        names.iter().filter_map(|name| name.parse().ok()).collect();
    let extension_permissions: BTreeSet<String> = names
        .iter()
        .filter(|name| name.parse::<Permission>().is_err())
        .cloned()
        .collect();

    let node_ids: Option<BTreeSet<NodeId>> = row.node_ids.as_ref().map(|value| {
        let ids: Vec<String> = serde_json::from_value(value.clone()).unwrap_or_default();
        ids.iter().filter_map(|id| id.parse().ok()).collect()
    });

    if row.name == ROOT_ADMIN_ROLE_NAME {
        return Ok(Role::root_admin(RoleId::from_uuid(row.id)));
    }

    Role::new(RoleId::from_uuid(row.id), row.name, permissions, node_ids)
        .map(|role| role.with_extension_permissions(extension_permissions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_permission_names_round_trip_through_the_role_payload() {
        let role = Role::new(
            RoleId::new(),
            "Auditors",
            BTreeSet::from([Permission::NodeList]),
            None,
        )
        .expect("valid role")
        .with_extension_permissions(BTreeSet::from(["audit view".to_owned()]));
        let row = role::Model {
            id: role.id().to_string().parse().expect("uuid"),
            name: role.name().to_owned(),
            permissions: permissions_json(&role),
            node_ids: None,
            built_in: false,
        };

        let decoded = to_domain(row).expect("decodes");

        assert_eq!(decoded.permission_names(), role.permission_names());
        assert!(decoded.grants_extension("audit view"));
    }
}
