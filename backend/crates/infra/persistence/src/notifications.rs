//! `PgNotificationPreferenceRepository`: per-server notification preferences
//! stored in Postgres.

use async_trait::async_trait;
use db_entities::parity::notification_preference as row;
use domain_notifications::{NotificationPreference, NotificationPreferenceRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode};

/// Stores per-user, per-server notification preferences in Postgres.
#[derive(Debug, Clone)]
pub struct PgNotificationPreferenceRepository {
    connection: DatabaseConnection,
}

impl PgNotificationPreferenceRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl NotificationPreferenceRepository for PgNotificationPreferenceRepository {
    async fn find(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<Option<NotificationPreference>, DomainError> {
        let stored = row::Entity::find()
            .filter(row::Column::UserId.eq(user_id.as_uuid()))
            .filter(row::Column::ServerId.eq(server_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        stored.map(|row| decode(&row.payload)).transpose()
    }

    async fn save(&self, preference: &NotificationPreference) -> Result<(), DomainError> {
        let existing = row::Entity::find()
            .filter(row::Column::UserId.eq(preference.user_id().as_uuid()))
            .filter(row::Column::ServerId.eq(preference.server_id().as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        match existing {
            Some(row) => {
                let mut active: row::ActiveModel = row.into();
                active.payload = Set(encode(preference)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                row::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    user_id: Set(preference.user_id().as_uuid()),
                    server_id: Set(preference.server_id().as_uuid()),
                    payload: Set(encode(preference)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }

        Ok(())
    }
}
