//! `PgUserRepository`: the `users` table behind the `UserRepository` port.

use async_trait::async_trait;
use db_entities::user;
use domain_users::{
    AppearanceMode, Email, PasswordHash, ProfilePreferences, User, UserRepository, Username,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

/// Stores users in Postgres.
#[derive(Debug, Clone)]
pub struct PgUserRepository {
    connection: DatabaseConnection,
}

impl PgUserRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl UserRepository for PgUserRepository {
    async fn create(&self, user: &User) -> Result<(), DomainError> {
        to_active(user)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: UserId) -> Result<Option<User>, DomainError> {
        let row = user::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_email(&self, email: &Email) -> Result<Option<User>, DomainError> {
        let row = user::Entity::find()
            .filter(user::Column::Email.eq(email.as_str()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_username(&self, username: &Username) -> Result<Option<User>, DomainError> {
        let row = user::Entity::find()
            .filter(user::Column::Username.eq(username.as_str()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_external_id(&self, external_id: &str) -> Result<Option<User>, DomainError> {
        let row = user::Entity::find()
            .filter(user::Column::ExternalId.eq(external_id))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, user: &User) -> Result<(), DomainError> {
        let mut active = to_active(user);
        active.id = sea_orm::Unchanged(user.id().as_uuid());

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: UserId) -> Result<(), DomainError> {
        user::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<User>, DomainError> {
        let rows = user::Entity::find()
            .order_by_asc(user::Column::Email)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }
}

/// Map the domain entity onto the columns, both directions sharing the field
/// mapping so a new field breaks both at once.
fn to_active(user: &User) -> user::ActiveModel {
    user::ActiveModel {
        id: Set(user.id().as_uuid()),
        email: Set(user.email().as_str().to_owned()),
        username: Set(user.username().map(ToString::to_string)),
        password_hash: Set(user.password_hash().as_str().to_owned()),
        is_admin: Set(user.is_admin()),
        totp_secret: Set(user.totp_secret().map(ToOwned::to_owned)),
        pending_totp_secret: Set(user.pending_totp_secret().map(ToOwned::to_owned)),
        display_name: Set(user.profile().display_name().map(ToOwned::to_owned)),
        language: Set(user.profile().language().map(ToOwned::to_owned)),
        timezone: Set(user.profile().timezone().map(ToOwned::to_owned)),
        appearance: Set(user.profile().appearance().map(appearance_str)),
        avatar: Set(user.profile().avatar().map(ToOwned::to_owned)),
        customization: Set(user
            .profile()
            .customization()
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}))),
        email_verified: Set(user.email_verified()),
        external_id: Set(user.external_id().map(ToOwned::to_owned)),
        externally_managed: Set(user.externally_managed()),
        recovery_codes: Set(serde_json::to_value(user.recovery_codes()).unwrap_or_default()),
        email_mfa_enabled: Set(user.email_mfa_enabled()),
    }
}

fn appearance_str(mode: AppearanceMode) -> String {
    match mode {
        AppearanceMode::System => "system".to_owned(),
        AppearanceMode::Light => "light".to_owned(),
        AppearanceMode::Dark => "dark".to_owned(),
    }
}

fn appearance_mode(text: &str) -> AppearanceMode {
    match text {
        "light" => AppearanceMode::Light,
        "dark" => AppearanceMode::Dark,
        _ => AppearanceMode::System,
    }
}

/// The column is NOT NULL with an empty-object default, so the default and an
/// explicit empty object both mean "no customization values set".
fn customization_from_column(value: serde_json::Value) -> Option<serde_json::Value> {
    if value.is_null() || value.as_object().is_some_and(serde_json::Map::is_empty) {
        None
    } else {
        Some(value)
    }
}

/// Map a row onto the domain entity, validating the values it stores.
fn to_domain(row: user::Model) -> Result<User, DomainError> {
    let id = UserId::from_uuid(row.id);
    let email = row.email.parse::<Email>()?;
    let hash = PasswordHash::from_encoded(row.password_hash)?;

    let username = row
        .username
        .map(|text| text.parse::<Username>())
        .transpose()?;

    let appearance = row.appearance.as_deref().map(appearance_mode);
    let customization = customization_from_column(row.customization);
    let profile = ProfilePreferences::with_extras(
        row.display_name,
        row.language,
        row.timezone,
        appearance,
        row.avatar,
        customization,
    )?;

    let recovery_codes: Vec<String> =
        serde_json::from_value(row.recovery_codes.clone()).unwrap_or_default();

    let mut user = User::new(id, email, hash, row.is_admin);
    user.set_totp_secrets(row.totp_secret, row.pending_totp_secret);
    user.restore(
        username,
        profile,
        row.email_verified,
        recovery_codes,
        row.email_mfa_enabled,
    );
    user.set_external_identity(row.external_id, row.externally_managed);

    Ok(user)
}
