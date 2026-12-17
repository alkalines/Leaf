//! Pg adapters for the SSO tables: identity providers, linked
//! identities, passkeys, and email-change records.

use async_trait::async_trait;
use db_entities::auth::{email_change, identity, passkey, provider};
use domain_sso::{
    EmailChangeRecord, EmailChangeRepository, IdentityProvider, IdentityProviderRepository,
    LinkedIdentity, LinkedIdentityRepository, PasskeyCredential, PasskeyRepository, ProviderKind,
};
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId, PasskeyId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use uuid::Uuid;

use crate::timestamp::{from_db, to_db};

/// Stores identity provider configurations in Postgres.
#[derive(Debug, Clone)]
pub struct PgIdentityProviderRepository {
    connection: DatabaseConnection,
}

impl PgIdentityProviderRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl IdentityProviderRepository for PgIdentityProviderRepository {
    async fn create(&self, record: &IdentityProvider) -> Result<(), DomainError> {
        to_active(record)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: IdentityProviderId,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        let row = provider::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(provider_to_domain).transpose()
    }

    async fn find_by_provider_id(
        &self,
        provider_id: &str,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        let rows = provider::Entity::find()
            .filter(provider::Column::ProviderId.eq(provider_id))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut converted: Vec<IdentityProvider> = rows
            .into_iter()
            .map(provider_to_domain)
            .collect::<Result<_, _>>()?;
        converted.sort_by_key(|record| !record.enabled());
        Ok(converted.into_iter().next())
    }

    async fn update(&self, record: &IdentityProvider) -> Result<(), DomainError> {
        let mut active = to_active(record);
        active.id = sea_orm::Unchanged(record.id().as_uuid());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: IdentityProviderId) -> Result<(), DomainError> {
        provider::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        let rows = provider::Entity::find()
            .order_by_asc(provider::Column::ProviderId)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(provider_to_domain).collect()
    }

    async fn list_enabled(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        let rows = provider::Entity::find()
            .filter(provider::Column::Enabled.eq(true))
            .order_by_asc(provider::Column::ProviderId)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(provider_to_domain).collect()
    }

    async fn find_enabled_for_organization(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        let row = provider::Entity::find()
            .filter(provider::Column::Enabled.eq(true))
            .filter(provider::Column::OrganizationId.eq(organization_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(provider_to_domain).transpose()
    }
}

fn to_active(record: &IdentityProvider) -> provider::ActiveModel {
    provider::ActiveModel {
        id: Set(record.id().as_uuid()),
        kind: Set(record.kind().as_str().to_owned()),
        provider_id: Set(record.provider_id().to_owned()),
        issuer: Set(record.issuer().map(str::to_owned)),
        client_id: Set(record.client_id().to_owned()),
        client_secret: Set(record.client_secret().to_owned()),
        scopes: Set(record.scopes().join(" ")),
        callback_url: Set(record.callback_url().to_owned()),
        enabled: Set(record.enabled()),
        organization_id: Set(record.organization_id().map(|id| id.as_uuid())),
    }
}

fn provider_to_domain(row: provider::Model) -> Result<IdentityProvider, DomainError> {
    let kind: ProviderKind = row.kind.parse()?;
    let scopes = row.scopes.split_whitespace().map(str::to_owned).collect();
    IdentityProvider::new(
        IdentityProviderId::from_uuid(row.id),
        kind,
        row.provider_id,
        row.issuer,
        row.client_id,
        row.client_secret,
        scopes,
        row.callback_url,
        row.enabled,
        row.organization_id.map(OrganizationId::from_uuid),
    )
}

/// Stores linked external identities in Postgres.
#[derive(Debug, Clone)]
pub struct PgLinkedIdentityRepository {
    connection: DatabaseConnection,
}

impl PgLinkedIdentityRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl LinkedIdentityRepository for PgLinkedIdentityRepository {
    async fn create(&self, record: &LinkedIdentity) -> Result<(), DomainError> {
        identity::ActiveModel {
            id: Set(Uuid::now_v7()),
            user_id: Set(record.user_id().as_uuid()),
            provider_id: Set(record.provider_id().to_owned()),
            subject: Set(record.subject().to_owned()),
            email: Set(record.email().map(str::to_owned)),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_subject(&self, subject: &str) -> Result<Option<LinkedIdentity>, DomainError> {
        let row = identity::Entity::find()
            .filter(identity::Column::Subject.eq(subject))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(identity_to_domain).transpose()
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<LinkedIdentity>, DomainError> {
        let rows = identity::Entity::find()
            .filter(identity::Column::UserId.eq(user_id.as_uuid()))
            .order_by_asc(identity::Column::Subject)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(identity_to_domain).collect()
    }

    async fn delete_by_subject(&self, subject: &str) -> Result<bool, DomainError> {
        let result = identity::Entity::delete_many()
            .filter(identity::Column::Subject.eq(subject))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(result.rows_affected > 0)
    }
}

fn identity_to_domain(row: identity::Model) -> Result<LinkedIdentity, DomainError> {
    LinkedIdentity::new(
        UserId::from_uuid(row.user_id),
        row.provider_id,
        row.subject,
        row.email,
    )
}

/// Stores passkey credentials in Postgres.
#[derive(Debug, Clone)]
pub struct PgPasskeyRepository {
    connection: DatabaseConnection,
}

impl PgPasskeyRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl PasskeyRepository for PgPasskeyRepository {
    async fn create(&self, record: &PasskeyCredential) -> Result<(), DomainError> {
        passkey_to_active(record)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: PasskeyId) -> Result<Option<PasskeyCredential>, DomainError> {
        let row = passkey::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(passkey_to_domain).transpose()
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<PasskeyCredential>, DomainError> {
        let rows = passkey::Entity::find()
            .filter(passkey::Column::UserId.eq(user_id.as_uuid()))
            .order_by_asc(passkey::Column::CreatedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(passkey_to_domain).collect()
    }

    async fn update(&self, record: &PasskeyCredential) -> Result<(), DomainError> {
        let mut active = passkey_to_active(record);
        active.id = sea_orm::Unchanged(record.id().as_uuid());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: PasskeyId) -> Result<bool, DomainError> {
        let result = passkey::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(result.rows_affected > 0)
    }
}

fn passkey_to_active(record: &PasskeyCredential) -> passkey::ActiveModel {
    passkey::ActiveModel {
        id: Set(record.id().as_uuid()),
        user_id: Set(record.user_id().as_uuid()),
        name: Set(record.name().to_owned()),
        credential: Set(record.credential().to_owned()),
        created_at: Set(to_db(record.created_at())),
    }
}

fn passkey_to_domain(row: passkey::Model) -> Result<PasskeyCredential, DomainError> {
    PasskeyCredential::new(
        PasskeyId::from_uuid(row.id),
        UserId::from_uuid(row.user_id),
        row.name,
        row.credential,
        from_db(row.created_at),
    )
}

/// Stores email-change activity records in Postgres.
#[derive(Debug, Clone)]
pub struct PgEmailChangeRepository {
    connection: DatabaseConnection,
}

impl PgEmailChangeRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EmailChangeRepository for PgEmailChangeRepository {
    async fn record(&self, record: &EmailChangeRecord) -> Result<(), DomainError> {
        email_change::ActiveModel {
            id: Set(record.id()),
            user_id: Set(record.user_id().as_uuid()),
            old_email: Set(record.old_email().to_owned()),
            new_email: Set(record.new_email().to_owned()),
            changed_at: Set(to_db(record.changed_at())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<EmailChangeRecord>, DomainError> {
        let rows = email_change::Entity::find()
            .filter(email_change::Column::UserId.eq(user_id.as_uuid()))
            .order_by_desc(email_change::Column::ChangedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                EmailChangeRecord::new(
                    row.id,
                    UserId::from_uuid(row.user_id),
                    row.old_email,
                    row.new_email,
                    from_db(row.changed_at),
                )
            })
            .collect())
    }

    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError> {
        email_change::Entity::find()
            .filter(email_change::Column::UserId.eq(user_id.as_uuid()))
            .filter(email_change::Column::ChangedAt.gte(to_db(since)))
            .count(&self.connection)
            .await
            .map_err(crate::error::from_db_err)
    }
}
