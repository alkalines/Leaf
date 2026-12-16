//! `PgApiKeyRepository`: the `api_keys` table behind the `ApiKeyRepository`
//! port.

use std::collections::BTreeSet;

use async_trait::async_trait;
use db_entities::api_key;
use domain_access::Permission;
use domain_api_keys::{ApiKey, ApiKeyRepository, KeyOwner};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, OrganizationId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::timestamp::{from_db, to_db};

/// Stores API keys in Postgres.
#[derive(Debug, Clone)]
pub struct PgApiKeyRepository {
    connection: DatabaseConnection,
}

impl PgApiKeyRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ApiKeyRepository for PgApiKeyRepository {
    async fn create(&self, record: &ApiKey) -> Result<(), DomainError> {
        to_active(record)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: ApiKeyId) -> Result<Option<ApiKey>, DomainError> {
        let row = api_key::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_prefix(&self, prefix: &str) -> Result<Option<ApiKey>, DomainError> {
        let row = api_key::Entity::find()
            .filter(api_key::Column::Prefix.eq(prefix))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, record: &ApiKey) -> Result<(), DomainError> {
        let mut active = to_active(record);
        active.id = sea_orm::Unchanged(record.id().as_uuid());

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<ApiKey>, DomainError> {
        let rows = api_key::Entity::find()
            .order_by_asc(api_key::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list_by_owner(&self, owner: KeyOwner) -> Result<Vec<ApiKey>, DomainError> {
        let rows = api_key::Entity::find()
            .filter(api_key::Column::OwnerType.eq(owner.kind()))
            .filter(api_key::Column::OwnerId.eq(owner_uuid(owner)))
            .order_by_asc(api_key::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }
}

fn owner_uuid(owner: KeyOwner) -> uuid::Uuid {
    match owner {
        KeyOwner::User(id) => id.as_uuid(),
        KeyOwner::Organization(id) => id.as_uuid(),
    }
}

fn to_active(record: &ApiKey) -> api_key::ActiveModel {
    let (owner_type, owner_id) = match record.owner() {
        KeyOwner::User(id) => ("user".to_owned(), id.as_uuid()),
        KeyOwner::Organization(id) => ("organization".to_owned(), id.as_uuid()),
    };

    api_key::ActiveModel {
        id: Set(record.id().as_uuid()),
        owner_type: Set(owner_type),
        owner_id: Set(owner_id),
        created_by: Set(record.created_by().as_uuid()),
        name: Set(record.name().to_owned()),
        prefix: Set(record.prefix().to_owned()),
        secret_hash: Set(record.secret_hash().to_owned()),
        scope: Set(scope_json(record.scope())),
        expires_at: Set(record.expires_at().map(to_db)),
        allowed_ips: Set(serde_json::to_value(record.allowed_ips()).unwrap_or_default()),
        last_used_at: Set(record.last_used_at().map(to_db)),
        revoked_at: Set(record.revoked_at().map(to_db)),
        created_at: Set(to_db(record.created_at())),
    }
}

fn scope_json(scope: &BTreeSet<Permission>) -> serde_json::Value {
    serde_json::to_value(
        scope
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect::<Vec<String>>(),
    )
    .unwrap_or_default()
}

fn to_domain(row: api_key::Model) -> Result<ApiKey, DomainError> {
    let owner = match row.owner_type.as_str() {
        "organization" => KeyOwner::Organization(OrganizationId::from_uuid(row.owner_id)),
        _ => KeyOwner::User(UserId::from_uuid(row.owner_id)),
    };

    let names: Vec<String> = serde_json::from_value(row.scope.clone()).unwrap_or_default();
    let scope: BTreeSet<Permission> = names.iter().filter_map(|name| name.parse().ok()).collect();
    let allowed_ips: Vec<String> =
        serde_json::from_value(row.allowed_ips.clone()).unwrap_or_default();

    let mut key = ApiKey::new(
        ApiKeyId::from_uuid(row.id),
        owner,
        UserId::from_uuid(row.created_by),
        row.name,
        row.prefix,
        row.secret_hash,
        scope,
        row.expires_at.map(from_db),
        allowed_ips,
        from_db(row.created_at),
    )?;

    if let Some(used) = row.last_used_at {
        key.touch(from_db(used));
    }
    if let Some(revoked) = row.revoked_at {
        key.revoke(from_db(revoked));
    }

    Ok(key)
}
