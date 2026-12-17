//! Repository ports for providers, linked identities, passkeys, and
//! email-change records, plus the contract suites every implementation
//! (in-memory fake and Postgres adapter) must honour.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId, PasskeyId, UserId};
use uuid::Uuid;

use crate::email_change::EmailChangeRecord;
use crate::identity::LinkedIdentity;
use crate::passkey::PasskeyCredential;
use crate::provider::{IdentityProvider, ProviderKind};

/// Storage for identity provider configurations.
#[async_trait]
pub trait IdentityProviderRepository: Send + Sync {
    /// Store a new provider configuration.
    async fn create(&self, provider: &IdentityProvider) -> Result<(), DomainError>;

    /// Find a provider by configuration identifier.
    async fn find_by_id(
        &self,
        id: IdentityProviderId,
    ) -> Result<Option<IdentityProvider>, DomainError>;

    /// Find a provider by its slug, preferring an enabled one.
    async fn find_by_provider_id(
        &self,
        provider_id: &str,
    ) -> Result<Option<IdentityProvider>, DomainError>;

    /// Replace the stored configuration.
    async fn update(&self, provider: &IdentityProvider) -> Result<(), DomainError>;

    /// Remove a provider configuration.
    async fn delete(&self, id: IdentityProviderId) -> Result<(), DomainError>;

    /// Every provider configuration.
    async fn list(&self) -> Result<Vec<IdentityProvider>, DomainError>;

    /// Every enabled provider, in insertion order.
    async fn list_enabled(&self) -> Result<Vec<IdentityProvider>, DomainError>;

    /// The enabled provider scoped to an organization, if any.
    async fn find_enabled_for_organization(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<IdentityProvider>, DomainError>;
}

/// Storage for linked external identities.
#[async_trait]
pub trait LinkedIdentityRepository: Send + Sync {
    /// Store a link, rejecting a subject another account already holds.
    async fn create(&self, identity: &LinkedIdentity) -> Result<(), DomainError>;

    /// Find the account a subject belongs to.
    async fn find_by_subject(&self, subject: &str) -> Result<Option<LinkedIdentity>, DomainError>;

    /// Every identity linked to a user.
    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<LinkedIdentity>, DomainError>;

    /// Remove a link by subject, reporting whether one existed.
    async fn delete_by_subject(&self, subject: &str) -> Result<bool, DomainError>;
}

/// Storage for passkey credentials.
#[async_trait]
pub trait PasskeyRepository: Send + Sync {
    /// Store a passkey, rejecting a credential another account holds.
    async fn create(&self, passkey: &PasskeyCredential) -> Result<(), DomainError>;

    /// Find a passkey by identifier.
    async fn find_by_id(&self, id: PasskeyId) -> Result<Option<PasskeyCredential>, DomainError>;

    /// Every passkey of a user.
    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<PasskeyCredential>, DomainError>;

    /// Replace the stored credential for an existing passkey.
    async fn update(&self, passkey: &PasskeyCredential) -> Result<(), DomainError>;

    /// Remove a passkey, reporting whether one existed.
    async fn delete(&self, id: PasskeyId) -> Result<bool, DomainError>;
}

/// Storage for email-change activity records.
#[async_trait]
pub trait EmailChangeRepository: Send + Sync {
    /// Record a change.
    async fn record(&self, record: &EmailChangeRecord) -> Result<(), DomainError>;

    /// Every record of a user, newest first.
    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<EmailChangeRecord>, DomainError>;

    /// How many changes a user made at or after an instant.
    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError>;
}

/// Seeds a database-backed contract needs (foreign keys point at users and
/// organizations, so the adapter test inserts those rows first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SsoSeed {
    /// A user the cases attach identities, passkeys, and records to.
    pub user: UserId,
    /// Another user, for cross-account refusal cases.
    pub other_user: UserId,
    /// An organization for scoped-provider cases.
    pub organization: OrganizationId,
}

fn oidc_provider(provider_id: &str, enabled: bool) -> IdentityProvider {
    IdentityProvider::new(
        IdentityProviderId::new(),
        ProviderKind::Oidc,
        provider_id,
        Some("https://issuer.example.com".to_owned()),
        "client-id",
        "client-secret",
        vec!["openid".to_owned(), "email".to_owned()],
        "https://panel.example.com/callback",
        enabled,
        None,
    )
    .expect("the contract only builds complete providers")
}

fn instant() -> Timestamp {
    "2026-12-16T10:00:00Z".parse().expect("valid instant")
}

/// Run the `IdentityProviderRepository` contract against one implementation.
///
/// # Panics
///
/// Panics when a contract case expectation fails.
pub async fn run_provider_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn IdentityProviderRepository>>,
{
    let repository = build().await;
    let stored = oidc_provider("oidc", true);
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
            .find_by_provider_id("oidc")
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository.list_enabled().await.expect("list succeeds"),
        vec![stored.clone()]
    );

    let mut disabled = oidc_provider("other", false);
    repository.create(&disabled).await.expect("create succeeds");
    assert_eq!(repository.list().await.expect("list succeeds").len(), 2);
    assert_eq!(
        repository
            .list_enabled()
            .await
            .expect("list succeeds")
            .len(),
        1
    );
    disabled.enable().expect("complete");
    repository.update(&disabled).await.expect("update succeeds");
    assert_eq!(
        repository
            .find_by_id(disabled.id())
            .await
            .expect("lookup succeeds")
            .map(|found| found.enabled()),
        Some(true)
    );
    repository
        .delete(disabled.id())
        .await
        .expect("delete succeeds");
    assert!(
        repository
            .find_by_id(disabled.id())
            .await
            .expect("lookup succeeds")
            .is_none()
    );
}

/// Run the `LinkedIdentityRepository` contract.
///
/// # Panics
///
/// Panics when a contract case expectation fails.
pub async fn run_identity_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn LinkedIdentityRepository>, SsoSeed)>,
{
    let (repository, seed) = build().await;
    let stored = LinkedIdentity::new(
        seed.user,
        "oidc",
        "subject-1",
        Some("a@example.com".to_owned()),
    )
    .expect("valid link");
    repository.create(&stored).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_subject("subject-1")
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository
            .list_for_user(seed.user)
            .await
            .expect("list succeeds"),
        vec![stored]
    );

    let clash =
        LinkedIdentity::new(seed.other_user, "oidc", "subject-1", None).expect("valid link");
    let error = repository
        .create(&clash)
        .await
        .expect_err("a subject belongs to one account");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    assert!(
        repository
            .delete_by_subject("subject-1")
            .await
            .expect("delete succeeds")
    );
    assert!(
        repository
            .find_by_subject("subject-1")
            .await
            .expect("lookup succeeds")
            .is_none()
    );
}

/// Run the `PasskeyRepository` contract.
///
/// # Panics
///
/// Panics when a contract case expectation fails.
pub async fn run_passkey_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn PasskeyRepository>, SsoSeed)>,
{
    let (repository, seed) = build().await;
    let mut stored = PasskeyCredential::new(
        PasskeyId::new(),
        seed.user,
        "Laptop",
        "credential-json-1",
        instant(),
    )
    .expect("valid passkey");
    repository.create(&stored).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    stored
        .set_credential("credential-json-2")
        .expect("non-empty");
    repository.update(&stored).await.expect("update succeeds");
    assert_eq!(
        repository
            .list_for_user(seed.user)
            .await
            .expect("list succeeds"),
        vec![stored.clone()]
    );
    assert!(
        repository
            .delete(stored.id())
            .await
            .expect("delete succeeds")
    );
    assert_eq!(
        repository
            .list_for_user(seed.user)
            .await
            .expect("list succeeds")
            .len(),
        0
    );
}

/// Run the `EmailChangeRepository` contract.
///
/// # Panics
///
/// Panics when a contract case expectation fails.
pub async fn run_email_change_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn EmailChangeRepository>, SsoSeed)>,
{
    let (repository, seed) = build().await;
    let record = EmailChangeRecord::new(
        Uuid::now_v7(),
        seed.user,
        "old@example.com",
        "new@example.com",
        instant(),
    );
    repository.record(&record).await.expect("record succeeds");
    assert_eq!(
        repository
            .list_for_user(seed.user)
            .await
            .expect("list succeeds"),
        vec![record]
    );
    assert_eq!(
        repository
            .count_since(seed.user, instant())
            .await
            .expect("count succeeds"),
        1
    );
    assert_eq!(
        repository
            .count_since(seed.user, "2026-12-17T10:00:00Z".parse().expect("valid"))
            .await
            .expect("count succeeds"),
        0
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{
        InMemoryEmailChangeRepository, InMemoryIdentityProviderRepository,
        InMemoryLinkedIdentityRepository, InMemoryPasskeyRepository,
    };

    fn seed() -> SsoSeed {
        SsoSeed {
            user: UserId::new(),
            other_user: UserId::new(),
            organization: OrganizationId::new(),
        }
    }

    #[tokio::test]
    async fn in_memory_repositories_honour_the_contracts() {
        run_provider_contract(|| async {
            Arc::new(InMemoryIdentityProviderRepository::default())
                as Arc<dyn IdentityProviderRepository>
        })
        .await;
        run_identity_contract(|| async {
            (
                Arc::new(InMemoryLinkedIdentityRepository::default())
                    as Arc<dyn LinkedIdentityRepository>,
                seed(),
            )
        })
        .await;
        run_passkey_contract(|| async {
            (
                Arc::new(InMemoryPasskeyRepository::default()) as Arc<dyn PasskeyRepository>,
                seed(),
            )
        })
        .await;
        run_email_change_contract(|| async {
            (
                Arc::new(InMemoryEmailChangeRepository::default())
                    as Arc<dyn EmailChangeRepository>,
                seed(),
            )
        })
        .await;
    }
}
