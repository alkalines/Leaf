//! `PgUserRepository`: the `users` table behind the `UserRepository` port.

use async_trait::async_trait;
use db_entities::user;
use domain_users::{Email, PasswordHash, User, UserRepository};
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
        user::ActiveModel {
            id: Set(user.id().as_uuid()),
            email: Set(user.email().as_str().to_owned()),
            password_hash: Set(user.password_hash().as_str().to_owned()),
            is_admin: Set(user.is_admin()),
            totp_secret: Set(user.totp_secret().map(ToOwned::to_owned)),
            pending_totp_secret: Set(user.pending_totp_secret().map(ToOwned::to_owned)),
            email_two_factor: Set(user.email_two_factor()),
        }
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

    async fn update(&self, user: &User) -> Result<(), DomainError> {
        let existing = user::Entity::find_by_id(user.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("user"))?;

        let mut active: user::ActiveModel = existing.into();
        active.email = Set(user.email().as_str().to_owned());
        active.password_hash = Set(user.password_hash().as_str().to_owned());
        active.is_admin = Set(user.is_admin());
        active.totp_secret = Set(user.totp_secret().map(ToOwned::to_owned));
        active.pending_totp_secret = Set(user.pending_totp_secret().map(ToOwned::to_owned));
        active.email_two_factor = Set(user.email_two_factor());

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

/// Map a row onto the domain entity, validating the values it stores.
fn to_domain(row: user::Model) -> Result<User, DomainError> {
    let id = UserId::from_uuid(row.id);
    let email = row.email.parse::<Email>()?;
    let hash = PasswordHash::from_encoded(row.password_hash)?;

    let mut user = User::new(id, email, hash, row.is_admin);
    user.set_totp_secrets(row.totp_secret, row.pending_totp_secret);
    user.set_email_two_factor(row.email_two_factor);
    Ok(user)
}
