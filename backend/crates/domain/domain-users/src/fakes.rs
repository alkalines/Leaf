//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::Mutex;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::directory::{
    AuthSettingsRepository, DirectoryAuthenticator, LdapSettings, LoginThrottle,
};
use crate::email::Email;
use crate::repository::UserRepository;
use crate::token::AuthToken;
use crate::token_repository::TokenRepository;
use crate::user::User;
use crate::username::Username;

/// A [`UserRepository`] that keeps records in memory.
///
/// Records live in insertion order so `list` is deterministic; the mutex is
/// internal, so the fake can be shared behind an `Arc` like the real adapter.
#[derive(Debug, Default)]
pub struct InMemoryUserRepository {
    users: Mutex<Vec<User>>,
}

impl InMemoryUserRepository {
    /// Seed the store, which the fake's own tests use.
    #[must_use]
    pub fn with_users(users: Vec<User>) -> Self {
        Self {
            users: Mutex::new(users),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<User>> {
        self.users
            .lock()
            .expect("the user store lock is not poisoned")
    }
}

#[async_trait]
impl UserRepository for InMemoryUserRepository {
    async fn create(&self, user: &User) -> Result<(), DomainError> {
        let mut users = self.lock();

        if users.iter().any(|stored| stored.email() == user.email()) {
            return Err(DomainError::conflict("email already registered"));
        }

        if let Some(username) = user.username()
            && users
                .iter()
                .any(|stored| stored.username() == Some(username))
        {
            return Err(DomainError::conflict("username already taken"));
        }

        if let Some(external_id) = user.external_id()
            && users
                .iter()
                .any(|stored| stored.external_id() == Some(external_id))
        {
            return Err(DomainError::conflict("external identifier already in use"));
        }

        users.push(user.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: UserId) -> Result<Option<User>, DomainError> {
        Ok(self.lock().iter().find(|user| user.id() == id).cloned())
    }

    async fn find_by_email(&self, email: &Email) -> Result<Option<User>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|user| user.email() == email)
            .cloned())
    }

    async fn find_by_username(&self, username: &Username) -> Result<Option<User>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|user| user.username() == Some(username))
            .cloned())
    }

    async fn find_by_external_id(&self, external_id: &str) -> Result<Option<User>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|user| user.external_id() == Some(external_id))
            .cloned())
    }

    async fn update(&self, user: &User) -> Result<(), DomainError> {
        let mut users = self.lock();

        if let Some(username) = user.username()
            && users
                .iter()
                .any(|stored| stored.id() != user.id() && stored.username() == Some(username))
        {
            return Err(DomainError::conflict("username already taken"));
        }

        if let Some(external_id) = user.external_id()
            && users
                .iter()
                .any(|stored| stored.id() != user.id() && stored.external_id() == Some(external_id))
        {
            return Err(DomainError::conflict("external identifier already in use"));
        }

        let stored = users
            .iter_mut()
            .find(|stored| stored.id() == user.id())
            .ok_or_else(|| DomainError::not_found("user"))?;

        *stored = user.clone();
        Ok(())
    }

    async fn delete(&self, id: UserId) -> Result<(), DomainError> {
        self.lock().retain(|user| user.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<User>, DomainError> {
        Ok(self.lock().clone())
    }
}

/// A [`TokenRepository`] that keeps tokens in memory.
#[derive(Debug, Default)]
pub struct InMemoryTokenRepository {
    tokens: Mutex<Vec<AuthToken>>,
}

#[async_trait]
impl TokenRepository for InMemoryTokenRepository {
    async fn create(&self, token: &AuthToken) -> Result<(), DomainError> {
        self.tokens
            .lock()
            .expect("the token lock is not poisoned")
            .push(token.clone());
        Ok(())
    }

    async fn find_by_hash(&self, token_hash: &str) -> Result<Option<AuthToken>, DomainError> {
        Ok(self
            .tokens
            .lock()
            .expect("the token lock is not poisoned")
            .iter()
            .find(|token| token.token_hash() == token_hash)
            .cloned())
    }

    async fn find_by_id(
        &self,
        id: leaf_kernel::id::TokenId,
    ) -> Result<Option<AuthToken>, DomainError> {
        Ok(self
            .tokens
            .lock()
            .expect("the token lock is not poisoned")
            .iter()
            .find(|token| token.id() == id)
            .cloned())
    }

    async fn update(&self, token: &AuthToken) -> Result<(), DomainError> {
        let mut tokens = self.tokens.lock().expect("the token lock is not poisoned");
        let stored = tokens
            .iter_mut()
            .find(|stored| stored.id() == token.id())
            .ok_or_else(|| DomainError::not_found("token"))?;
        *stored = token.clone();
        Ok(())
    }

    async fn delete_for_user(
        &self,
        user_id: leaf_kernel::id::UserId,
        kind: crate::token::TokenKind,
    ) -> Result<(), DomainError> {
        self.tokens
            .lock()
            .expect("the token lock is not poisoned")
            .retain(|token| !(token.user_id() == user_id && token.kind() == kind));
        Ok(())
    }
}

/// An [`AuthSettingsRepository`] that keeps the LDAP settings and throttle
/// policy in memory.
#[derive(Debug, Default)]
pub struct InMemoryAuthSettingsRepository {
    ldap: Mutex<Option<LdapSettings>>,
    throttle: Mutex<LoginThrottle>,
}

impl InMemoryAuthSettingsRepository {
    fn lock_ldap(&self) -> std::sync::MutexGuard<'_, Option<LdapSettings>> {
        self.ldap
            .lock()
            .expect("the LDAP settings lock is not poisoned")
    }

    fn lock_throttle(&self) -> std::sync::MutexGuard<'_, LoginThrottle> {
        self.throttle
            .lock()
            .expect("the throttle lock is not poisoned")
    }
}

#[async_trait]
impl AuthSettingsRepository for InMemoryAuthSettingsRepository {
    async fn load_ldap(&self) -> Result<Option<LdapSettings>, DomainError> {
        Ok(self.lock_ldap().clone())
    }

    async fn save_ldap(&self, settings: &LdapSettings) -> Result<(), DomainError> {
        *self.lock_ldap() = Some(settings.clone());
        Ok(())
    }

    async fn load_login_throttle(&self) -> Result<LoginThrottle, DomainError> {
        Ok(*self.lock_throttle())
    }

    async fn save_login_throttle(&self, throttle: &LoginThrottle) -> Result<(), DomainError> {
        *self.lock_throttle() = *throttle;
        Ok(())
    }
}

/// A [`DirectoryAuthenticator`] that accepts a fixed password when LDAP is
/// enabled.
#[derive(Debug, Default)]
pub struct InMemoryDirectoryAuthenticator {
    expected: Mutex<Option<String>>,
}

impl InMemoryDirectoryAuthenticator {
    /// Accept credentials whose password equals `password`.
    pub fn accept_password(&self, password: Option<String>) {
        *self
            .expected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = password;
    }
}

#[async_trait]
impl DirectoryAuthenticator for InMemoryDirectoryAuthenticator {
    async fn verify(
        &self,
        settings: &LdapSettings,
        _email: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        if !settings.is_enabled() {
            return Err(DomainError::Forbidden);
        }
        match self
            .expected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_deref()
        {
            Some(expected) if expected == password => Ok(()),
            _ => Err(DomainError::Forbidden),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::password::PasswordHash;

    fn user(email: &str) -> User {
        User::new(
            UserId::new(),
            Email::from_str(email).expect("valid"),
            PasswordHash::from_encoded("$argon2id$hash").expect("valid"),
            false,
        )
    }

    #[tokio::test]
    async fn seeded_repository_reports_the_seed() {
        let seeded = InMemoryUserRepository::with_users(vec![user("seed@example.com")]);

        assert_eq!(seeded.list().await.expect("list succeeds").len(), 1);
    }

    #[tokio::test]
    async fn updating_a_missing_user_reports_not_found() {
        let repository = InMemoryUserRepository::default();

        let error = repository
            .update(&user("ghost@example.com"))
            .await
            .expect_err("nothing to update");

        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }
}
