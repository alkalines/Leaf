//! `PgActiveOrganizationStore`: each user's active-organization choice kept
//! in the `settings` table.

use app_organizations::ActiveOrganizationStore;
use async_trait::async_trait;
use db_entities::settings;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{OrganizationId, UserId};
use sea_orm::sea_query::OnConflict;
use sea_orm::{DatabaseConnection, EntityTrait, Set};

/// Settings key prefix under which per-user choices are stored.
const KEY_PREFIX: &str = "active_organization:";

/// Stores active-organization choices in Postgres.
#[derive(Debug, Clone)]
pub struct PgActiveOrganizationStore {
    connection: DatabaseConnection,
}

impl PgActiveOrganizationStore {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ActiveOrganizationStore for PgActiveOrganizationStore {
    async fn get_active(&self, user_id: UserId) -> Result<Option<OrganizationId>, DomainError> {
        let row = settings::Entity::find_by_id(settings_key(user_id))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let Some(row) = row else {
            return Ok(None);
        };

        decode_active(row.value)
    }

    async fn set_active(
        &self,
        user_id: UserId,
        organization_id: Option<OrganizationId>,
    ) -> Result<(), DomainError> {
        let value = match organization_id {
            Some(organization_id) => serde_json::Value::String(organization_id.to_string()),
            None => serde_json::Value::Null,
        };

        settings::Entity::insert(settings::ActiveModel {
            key: Set(settings_key(user_id)),
            value: Set(value),
        })
        .on_conflict(
            OnConflict::column(settings::Column::Key)
                .update_column(settings::Column::Value)
                .to_owned(),
        )
        .exec(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }
}

/// The settings row key for a user's choice.
fn settings_key(user_id: UserId) -> String {
    format!("{KEY_PREFIX}{user_id}")
}

/// Decode the stored JSON document: an organization id string or null.
fn decode_active(value: serde_json::Value) -> Result<Option<OrganizationId>, DomainError> {
    match value {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(text) => text
            .parse::<OrganizationId>()
            .map(Some)
            .map_err(|_| DomainError::validation("active_organization", "not a UUID")),
        _ => Err(DomainError::validation(
            "active_organization",
            "expected an organization id or null",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_null_means_no_active_organization() {
        assert_eq!(decode_active(serde_json::Value::Null), Ok(None));
    }

    #[test]
    fn stored_id_round_trips() {
        let organization = OrganizationId::new();
        let value = serde_json::Value::String(organization.to_string());

        assert_eq!(decode_active(value), Ok(Some(organization)));
    }

    #[test]
    fn stored_non_uuid_is_rejected() {
        let value = serde_json::Value::String("not-an-id".to_owned());

        assert!(matches!(
            decode_active(value),
            Err(DomainError::Validation { .. })
        ));
    }
}
