//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::Mutex;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::email::Email;
use crate::repository::UserRepository;
use crate::user::User;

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

    async fn update(&self, user: &User) -> Result<(), DomainError> {
        let mut users = self.lock();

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
