//! `PgSettingsRepository`: the `settings` table behind the `SettingsRepository`
//! port.

use async_trait::async_trait;
use db_entities::settings;
use domain_settings::{Branding, PanelSettings, SettingsRepository};
use leaf_kernel::error::DomainError;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, Set};

/// The settings row key the branding document lives under.
const BRANDING_KEY: &str = "branding";

/// The settings row key the runtime panel settings document lives under.
const PANEL_KEY: &str = "panel";

/// Stores installation settings in Postgres.
#[derive(Debug, Clone)]
pub struct PgSettingsRepository {
    connection: DatabaseConnection,
    default_language: String,
}

impl PgSettingsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self {
            connection,
            default_language: leaf_kernel::language::DEFAULT_LANGUAGE.to_owned(),
        }
    }

    /// Use the installation default language for panel settings that do not
    /// exist yet.
    #[must_use]
    pub fn with_default_language(mut self, language: impl Into<String>) -> Self {
        self.default_language = language.into();
        self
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
        self.save_json(BRANDING_KEY, value).await
    }

    async fn load_panel_settings(&self) -> Result<PanelSettings, DomainError> {
        let row = settings::Entity::find_by_id(PANEL_KEY.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        match row {
            Some(row) => Ok(serde_json::from_value(row.value).unwrap_or_default()),
            None => {
                Ok(PanelSettings::default().with_default_language(self.default_language.clone()))
            }
        }
    }

    async fn save_panel_settings(&self, settings: &PanelSettings) -> Result<(), DomainError> {
        let value = serde_json::to_value(settings).unwrap_or_default();
        self.save_json(PANEL_KEY, value).await
    }
}

impl PgSettingsRepository {
    async fn save_json(&self, key: &str, value: serde_json::Value) -> Result<(), DomainError> {
        let existing = settings::Entity::find_by_id(key.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        if existing.is_some() {
            let active = settings::ActiveModel {
                key: sea_orm::Unchanged(key.to_owned()),
                value: Set(value),
            };
            active
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        } else {
            settings::ActiveModel {
                key: Set(key.to_owned()),
                value: Set(value),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_settings_document_without_random_database_selection_defaults_to_enabled() {
        let mut stored = serde_json::to_value(PanelSettings::default()).expect("serializes");
        stored
            .as_object_mut()
            .expect("an object")
            .remove("client_databases_allow_random");

        let restored: PanelSettings = serde_json::from_value(stored).expect("deserializes");

        assert!(restored.client_databases_allow_random());
    }
}
