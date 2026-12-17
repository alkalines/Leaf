//! The auth-token repository port and its contract suite.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::TokenId;

use crate::token::{AuthToken, TokenKind};

/// Storage for [`AuthToken`] records.
#[async_trait]
pub trait TokenRepository: Send + Sync {
    /// Store a new token.
    async fn create(&self, token: &AuthToken) -> Result<(), DomainError>;

    /// Find a token by the digest of its secret.
    async fn find_by_hash(&self, token_hash: &str) -> Result<Option<AuthToken>, DomainError>;

    /// Find a token by identifier.
    async fn find_by_id(&self, id: TokenId) -> Result<Option<AuthToken>, DomainError>;

    /// Replace the stored token.
    async fn update(&self, token: &AuthToken) -> Result<(), DomainError>;

    /// Delete every unused token of a kind for a user.
    async fn delete_for_user(
        &self,
        user_id: leaf_kernel::id::UserId,
        kind: TokenKind,
    ) -> Result<(), DomainError>;
}

/// Run the [`TokenRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn TokenRepository>>,
{
    creates_and_finds(build().await.as_ref()).await;
    consumes_and_deletes(build().await.as_ref()).await;
}

fn token(hash: &str) -> AuthToken {
    AuthToken::new(
        leaf_kernel::id::TokenId::new(),
        TokenKind::PasswordReset,
        leaf_kernel::id::UserId::new(),
        hash,
        "2026-12-15T11:00:00Z".parse().expect("valid instant"),
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    )
}

async fn creates_and_finds(repository: &dyn TokenRepository) {
    let stored = token("hash-one");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_hash("hash-one")
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn consumes_and_deletes(repository: &dyn TokenRepository) {
    let stored = token("hash-two");
    let user = stored.user_id();
    repository.create(&stored).await.expect("create succeeds");

    let mut consumed = stored.clone();
    consumed
        .consume("2026-12-15T10:30:00Z".parse().expect("valid instant"))
        .expect("consumes");
    repository.update(&consumed).await.expect("update succeeds");
    assert_eq!(
        repository
            .find_by_hash("hash-two")
            .await
            .expect("lookup succeeds"),
        Some(consumed)
    );

    repository
        .delete_for_user(user, TokenKind::PasswordReset)
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository
            .find_by_hash("hash-two")
            .await
            .expect("lookup succeeds"),
        None
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryTokenRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn TokenRepository> = Arc::new(InMemoryTokenRepository::default());
            repository
        })
        .await;
    }
}
