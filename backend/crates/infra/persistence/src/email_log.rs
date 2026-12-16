//! `PgEmailChangeLog`: the `email_changes` table behind the `EmailChangeLog`
//! port.

use app_auth::EmailChangeLog;
use async_trait::async_trait;
use db_entities::auth::email_change;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    Set,
};
use uuid::Uuid;

use crate::timestamp::to_db;

/// Records email changes in Postgres for throttling.
#[derive(Debug, Clone)]
pub struct PgEmailChangeLog {
    connection: DatabaseConnection,
}

impl PgEmailChangeLog {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl EmailChangeLog for PgEmailChangeLog {
    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError> {
        email_change::Entity::find()
            .filter(email_change::Column::UserId.eq(user_id.as_uuid()))
            .filter(email_change::Column::ChangedAt.gte(to_db(since)))
            .count(&self.connection)
            .await
            .map_err(crate::error::from_db_err)
    }

    async fn record(
        &self,
        user_id: UserId,
        old_email: &str,
        new_email: &str,
        at: Timestamp,
    ) -> Result<(), DomainError> {
        email_change::ActiveModel {
            id: Set(Uuid::now_v7()),
            user_id: Set(user_id.as_uuid()),
            old_email: Set(old_email.to_owned()),
            new_email: Set(new_email.to_owned()),
            changed_at: Set(to_db(at)),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }
}
