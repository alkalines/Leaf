//! The API key repository port and its contract suite.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use domain_access::Permission;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, UserId};

use crate::key::{ApiKey, KeyOwner};

/// Storage for [`ApiKey`] records.
#[async_trait]
pub trait ApiKeyRepository: Send + Sync {
    /// Store a new key.
    async fn create(&self, key: &ApiKey) -> Result<(), DomainError>;

    /// Find a key by identifier.
    async fn find_by_id(&self, id: ApiKeyId) -> Result<Option<ApiKey>, DomainError>;

    /// Find a key by its visible prefix.
    async fn find_by_prefix(&self, prefix: &str) -> Result<Option<ApiKey>, DomainError>;

    /// Replace the stored key.
    async fn update(&self, key: &ApiKey) -> Result<(), DomainError>;

    /// Every key.
    async fn list(&self) -> Result<Vec<ApiKey>, DomainError>;

    /// Every key owned by `owner`.
    async fn list_by_owner(&self, owner: KeyOwner) -> Result<Vec<ApiKey>, DomainError>;
}

/// Run the [`ApiKeyRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn ApiKeyRepository>>,
{
    creates_and_finds(build().await.as_ref()).await;
    updates_a_key(build().await.as_ref()).await;
    lists_by_owner(build().await.as_ref()).await;
}

fn key(owner: KeyOwner, prefix: &str) -> ApiKey {
    ApiKey::new(
        ApiKeyId::new(),
        owner,
        UserId::new(),
        "CI",
        prefix,
        "hash",
        BTreeSet::from([Permission::ServerList]),
        None,
        Vec::new(),
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    )
    .expect("valid key")
}

async fn creates_and_finds(repository: &dyn ApiKeyRepository) {
    let stored = key(KeyOwner::User(UserId::new()), "leaf_one");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository
            .find_by_prefix("leaf_one")
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn updates_a_key(repository: &dyn ApiKeyRepository) {
    let mut stored = key(KeyOwner::User(UserId::new()), "leaf_update");
    repository.create(&stored).await.expect("create succeeds");

    stored.revoke("2026-12-15T11:00:00Z".parse().expect("valid instant"));
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("present");
    assert!(found.is_revoked());
}

async fn lists_by_owner(repository: &dyn ApiKeyRepository) {
    let owner = KeyOwner::User(UserId::new());
    let other = KeyOwner::User(UserId::new());
    let mine = key(owner, "leaf_mine");
    let theirs = key(other, "leaf_theirs");
    repository.create(&mine).await.expect("create succeeds");
    repository.create(&theirs).await.expect("create succeeds");

    let listed = repository
        .list_by_owner(owner)
        .await
        .expect("list succeeds");
    assert_eq!(listed, vec![mine]);
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryApiKeyRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn ApiKeyRepository> =
                Arc::new(InMemoryApiKeyRepository::default());
            repository
        })
        .await;
    }
}
