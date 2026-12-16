//! `PgTokenRepository`: the `auth_tokens` table behind the `TokenRepository` port.

use async_trait::async_trait;
use db_entities::auth::token;
use domain_users::{AuthToken, TokenKind, TokenRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{TokenId, UserId};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::timestamp::{from_db, to_db};

/// Stores single-use auth tokens in Postgres.
#[derive(Debug, Clone)]
pub struct PgTokenRepository {
    connection: DatabaseConnection,
}

impl PgTokenRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl TokenRepository for PgTokenRepository {
    async fn create(&self, record: &AuthToken) -> Result<(), DomainError> {
        to_active(record)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_hash(&self, token_hash: &str) -> Result<Option<AuthToken>, DomainError> {
        let row = token::Entity::find()
            .filter(token::Column::TokenHash.eq(token_hash))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(to_domain).transpose()
    }

    async fn find_by_id(&self, id: TokenId) -> Result<Option<AuthToken>, DomainError> {
        let row = token::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(to_domain).transpose()
    }

    async fn update(&self, record: &AuthToken) -> Result<(), DomainError> {
        let mut active = to_active(record);
        active.id = sea_orm::Unchanged(record.id().as_uuid());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete_for_user(&self, user_id: UserId, kind: TokenKind) -> Result<(), DomainError> {
        token::Entity::delete_many()
            .filter(token::Column::UserId.eq(user_id.as_uuid()))
            .filter(token::Column::Kind.eq(kind.as_str()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }
}

fn to_active(record: &AuthToken) -> token::ActiveModel {
    token::ActiveModel {
        id: Set(record.id().as_uuid()),
        kind: Set(record.kind().as_str().to_owned()),
        user_id: Set(record.user_id().as_uuid()),
        token_hash: Set(record.token_hash().to_owned()),
        expires_at: Set(to_db(record.expires_at())),
        used_at: Set(record.used_at().map(to_db)),
        created_at: Set(to_db(record.created_at())),
    }
}

fn to_domain(row: token::Model) -> Result<AuthToken, DomainError> {
    let mut record = AuthToken::new(
        TokenId::from_uuid(row.id),
        TokenKind::parse(&row.kind)?,
        UserId::from_uuid(row.user_id),
        row.token_hash,
        from_db(row.expires_at),
        from_db(row.created_at),
    );
    record.set_used_at(row.used_at.map(from_db));
    Ok(record)
}
