//! The user repository port and its contract suite.
//!
//! Every implementation (the in-memory fake here, `PgUserRepository` later)
//! runs [`run_contract`], so a fake cannot drift from the real adapter.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::email::Email;
use crate::user::User;
use crate::username::Username;

/// Storage for [`User`] records.
#[async_trait]
pub trait UserRepository: Send + Sync {
    /// Store a new user, rejecting an address another account already holds.
    async fn create(&self, user: &User) -> Result<(), DomainError>;

    /// Find a user by identifier.
    async fn find_by_id(&self, id: UserId) -> Result<Option<User>, DomainError>;

    /// Find a user by the address they log in with.
    async fn find_by_email(&self, email: &Email) -> Result<Option<User>, DomainError>;

    /// Find a user by their canonical username.
    async fn find_by_username(&self, username: &Username) -> Result<Option<User>, DomainError>;

    /// Find a user by an external directory identifier.
    async fn find_by_external_id(&self, external_id: &str) -> Result<Option<User>, DomainError>;

    /// Replace the stored record for an existing user.
    async fn update(&self, user: &User) -> Result<(), DomainError>;

    /// Remove a user, if present.
    async fn delete(&self, id: UserId) -> Result<(), DomainError>;

    /// Every user, in a stable order.
    async fn list(&self) -> Result<Vec<User>, DomainError>;
}

/// Run the [`UserRepository`] contract against one implementation.
///
/// `build` hands out a repository with no rows, and it is awaited because an
/// adapter backed by a database clears its rows asynchronously; the fake simply
/// returns a new instance. The suite calls it once per case, so the cases stay
/// independent.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn UserRepository>>,
{
    creates_and_finds_by_id(build().await.as_ref()).await;
    creates_and_finds_by_email(build().await.as_ref()).await;
    creates_and_finds_by_username(build().await.as_ref()).await;
    rejects_a_taken_email(build().await.as_ref()).await;
    rejects_a_taken_username(build().await.as_ref()).await;
    finds_by_external_id(build().await.as_ref()).await;
    rejects_a_taken_external_id(build().await.as_ref()).await;
    updates_an_existing_user(build().await.as_ref()).await;
    deletes_a_user(build().await.as_ref()).await;
    lists_every_user(build().await.as_ref()).await;
    reports_a_missing_user_as_absent(build().await.as_ref()).await;
}

fn user(email: &str) -> User {
    use std::str::FromStr;

    User::new(
        UserId::new(),
        Email::from_str(email).expect("the suite only builds valid addresses"),
        crate::password::PasswordHash::from_encoded("$argon2id$hash").expect("valid"),
        false,
    )
}

async fn creates_and_finds_by_id(repository: &dyn UserRepository) {
    let stored = user("by-id@example.com");

    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn creates_and_finds_by_email(repository: &dyn UserRepository) {
    let stored = user("by-email@example.com");

    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_email(stored.email())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn creates_and_finds_by_username(repository: &dyn UserRepository) {
    let mut stored = user("by-username@example.com");
    let username: Username = "alice".parse().expect("valid");
    stored
        .set_username(username.clone())
        .expect("a fresh account accepts a username");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_username(&username)
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn rejects_a_taken_email(repository: &dyn UserRepository) {
    let stored = user("taken@example.com");
    repository.create(&stored).await.expect("create succeeds");

    let error = repository
        .create(&user("taken@example.com"))
        .await
        .expect_err("a second account cannot hold the same address");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn rejects_a_taken_username(repository: &dyn UserRepository) {
    let mut first = user("first@example.com");
    first
        .set_username("taken".parse().expect("valid"))
        .expect("sets");
    repository.create(&first).await.expect("create succeeds");

    let mut second = user("second@example.com");
    second
        .set_username("taken".parse().expect("valid"))
        .expect("sets");

    let error = repository
        .create(&second)
        .await
        .expect_err("a username identifies one account");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn finds_by_external_id(repository: &dyn UserRepository) {
    let mut stored = user("external@example.com");
    stored.set_external_identity(Some("ext-1".to_owned()), false);
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_external_id("ext-1")
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
    assert_eq!(
        repository
            .find_by_external_id("ext-none")
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn rejects_a_taken_external_id(repository: &dyn UserRepository) {
    let mut first = user("ext-first@example.com");
    first.set_external_identity(Some("dup".to_owned()), false);
    repository.create(&first).await.expect("create succeeds");

    let mut second = user("ext-second@example.com");
    second.set_external_identity(Some("dup".to_owned()), false);

    let error = repository
        .create(&second)
        .await
        .expect_err("an external identifier is unique");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn updates_an_existing_user(repository: &dyn UserRepository) {
    let mut stored = user("update@example.com");
    repository.create(&stored).await.expect("create succeeds");

    stored.set_admin(true);
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the user is present");

    assert!(found.is_admin());
}

async fn deletes_a_user(repository: &dyn UserRepository) {
    let stored = user("delete@example.com");
    repository.create(&stored).await.expect("create succeeds");

    repository
        .delete(stored.id())
        .await
        .expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn lists_every_user(repository: &dyn UserRepository) {
    let first = user("list-one@example.com");
    let second = user("list-two@example.com");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let listed = repository.list().await.expect("list succeeds");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));
}

async fn reports_a_missing_user_as_absent(repository: &dyn UserRepository) {
    assert_eq!(
        repository
            .find_by_id(UserId::new())
            .await
            .expect("lookup succeeds"),
        None
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryUserRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn UserRepository> = Arc::new(InMemoryUserRepository::default());
            repository
        })
        .await;
    }
}
