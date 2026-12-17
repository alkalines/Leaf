//! `PgChallengeStore`: WebAuthn ceremony state in the `sso_challenges` table.

use app_sso::ChallengeStore;
use async_trait::async_trait;
use db_entities::auth::sso_challenge;
use leaf_kernel::error::DomainError;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    DatabaseConnection, DatabaseTransaction, EntityTrait, QuerySelect, Set, TransactionTrait,
};

use crate::timestamp::to_db;

/// Stores short-lived WebAuthn challenges in Postgres.
#[derive(Debug, Clone)]
pub struct PgChallengeStore {
    connection: DatabaseConnection,
}

impl PgChallengeStore {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ChallengeStore for PgChallengeStore {
    async fn put(&self, key: &str, value: &str) -> Result<(), DomainError> {
        sso_challenge::Entity::insert(sso_challenge::ActiveModel {
            key: Set(key.to_owned()),
            value: Set(value.to_owned()),
            created_at: Set(to_db(jiff::Timestamp::now())),
        })
        .on_conflict(
            OnConflict::column(sso_challenge::Column::Key)
                .update_columns([
                    sso_challenge::Column::Value,
                    sso_challenge::Column::CreatedAt,
                ])
                .to_owned(),
        )
        .exec(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn take(&self, key: &str) -> Result<Option<String>, DomainError> {
        // Selecting and deleting in one transaction makes the challenge
        // single use even when two requests arrive together.
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;

        let outcome = take_in(&transaction, key).await;

        match outcome {
            Ok(value) => {
                transaction
                    .commit()
                    .await
                    .map_err(crate::error::from_db_err)?;
                Ok(value)
            }
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }
}

/// Select the row with an exclusive lock and delete it inside the transaction.
async fn take_in(
    transaction: &DatabaseTransaction,
    key: &str,
) -> Result<Option<String>, DomainError> {
    let row = sso_challenge::Entity::find_by_id(key.to_owned())
        .lock_exclusive()
        .one(transaction)
        .await
        .map_err(crate::error::from_db_err)?;

    let Some(row) = row else {
        return Ok(None);
    };

    sso_challenge::Entity::delete_by_id(key.to_owned())
        .exec(transaction)
        .await
        .map_err(crate::error::from_db_err)?;

    Ok(Some(row.value))
}
