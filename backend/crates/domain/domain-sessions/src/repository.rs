//! The device-session repository port and its contract suite.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};

use crate::session::DeviceSession;

/// Storage for [`DeviceSession`] records.
#[async_trait]
pub trait SessionRepository: Send + Sync {
    /// Store a new session.
    async fn create(&self, session: &DeviceSession) -> Result<(), DomainError>;

    /// Find a session by identifier.
    async fn find_by_id(&self, id: SessionId) -> Result<Option<DeviceSession>, DomainError>;

    /// Replace the stored session.
    async fn update(&self, session: &DeviceSession) -> Result<(), DomainError>;

    /// Delete a session, reporting whether it existed.
    async fn delete(&self, id: SessionId) -> Result<bool, DomainError>;

    /// Every session of a user, newest first.
    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<DeviceSession>, DomainError>;

    /// Delete every session of a user except `keep`, returning how many went.
    async fn delete_others(
        &self,
        user_id: UserId,
        keep: Option<SessionId>,
    ) -> Result<u64, DomainError>;

    /// Delete every session of a user, returning how many went.
    async fn delete_by_user(&self, user_id: UserId) -> Result<u64, DomainError>;
}

/// The users a database-backed adapter needs rows for before storing a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed {
    /// The user who owns the sessions under test.
    pub user: UserId,
    /// A second user, for the isolation case.
    pub other_user: UserId,
}

/// Run the [`SessionRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn SessionRepository>, Seed)>,
{
    let (repository, seed) = build().await;
    creates_and_finds(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    updates_a_session(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    lists_only_the_users_sessions(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    deletes_one_and_others(repository.as_ref(), seed).await;
}

fn session(user: UserId, name: &str) -> DeviceSession {
    let at = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    let expires = "2026-12-15T11:00:00Z".parse().expect("valid instant");

    DeviceSession::new(SessionId::new(), user, name, at, expires, false)
        .with_client(Some("127.0.0.1".to_owned()), Some("agent".to_owned()))
}

async fn creates_and_finds(repository: &dyn SessionRepository, seed: Seed) {
    let stored = session(seed.user, "Laptop");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn updates_a_session(repository: &dyn SessionRepository, seed: Seed) {
    let mut stored = session(seed.user, "Phone");
    repository.create(&stored).await.expect("create succeeds");

    stored.rename("Renamed").expect("valid name");
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("still present");
    assert_eq!(found.name(), "Renamed");
}

async fn lists_only_the_users_sessions(repository: &dyn SessionRepository, seed: Seed) {
    let first = session(seed.user, "One");
    let second = session(seed.user, "Two");
    let other = session(seed.other_user, "Other");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");
    repository.create(&other).await.expect("create succeeds");

    let listed = repository
        .list_by_user(seed.user)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|s| s.user_id() == seed.user));
}

async fn deletes_one_and_others(repository: &dyn SessionRepository, seed: Seed) {
    let first = session(seed.user, "First");
    let second = session(seed.user, "Second");
    let third = session(seed.user, "Third");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");
    repository.create(&third).await.expect("create succeeds");

    assert!(
        repository
            .delete(first.id())
            .await
            .expect("delete succeeds")
    );
    assert!(
        !repository
            .delete(first.id())
            .await
            .expect("delete is idempotent")
    );

    let removed = repository
        .delete_others(seed.user, Some(second.id()))
        .await
        .expect("revoke succeeds");
    assert_eq!(removed, 1);

    let left = repository
        .list_by_user(seed.user)
        .await
        .expect("list succeeds");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id(), second.id());

    assert_eq!(
        repository
            .delete_by_user(seed.user)
            .await
            .expect("revoke all succeeds"),
        1
    );
    assert_eq!(
        repository
            .list_by_user(seed.user)
            .await
            .expect("list succeeds"),
        Vec::<crate::session::DeviceSession>::new()
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemorySessionRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let seed = Seed {
                user: UserId::new(),
                other_user: UserId::new(),
            };
            let repository: Arc<dyn SessionRepository> =
                Arc::new(InMemorySessionRepository::default());
            (repository, seed)
        })
        .await;
    }
}
