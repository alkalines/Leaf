//! `PgSettingsRepository`: the `settings` table behind the `SettingsRepository`
//! port.

use async_trait::async_trait;
use db_entities::settings;
use domain_settings::{Branding, SettingsRepository};
use leaf_kernel::error::DomainError;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, Set};

/// The settings row key the branding document lives under.
const BRANDING_KEY: &str = "branding";

/// Stores installation settings in Postgres.
#[derive(Debug, Clone)]
pub struct PgSettingsRepository {
    connection: DatabaseConnection,
}

impl PgSettingsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl SettingsRepository for PgSettingsRepository {
    async fn load_branding(&self) -> Result<Branding, DomainError> {
        let row = settings::Entity::find_by_id(BRANDING_KEY.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        match row {
            Some(row) => Ok(serde_json::from_value(row.value).unwrap_or_default()),
            None => Ok(Branding::default()),
        }
    }

    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError> {
        let value = serde_json::to_value(branding).unwrap_or_default();

        let existing = settings::Entity::find_by_id(BRANDING_KEY.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        if existing.is_some() {
            let mut active: settings::ActiveModel = settings::ActiveModel {
                key: Set(BRANDING_KEY.to_owned()),
                value: Set(value),
            };
            active.key = sea_orm::Unchanged(BRANDING_KEY.to_owned());
            active
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        } else {
            settings::ActiveModel {
                key: Set(BRANDING_KEY.to_owned()),
                value: Set(value),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }

        Ok(())
    }
}
