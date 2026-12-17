//! The organization repository port and its contract suite.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};

use crate::organization::{Invitation, Membership, Organization};

/// Storage for organizations, memberships, and invitations.
#[async_trait]
pub trait OrganizationRepository: Send + Sync {
    /// Store a new organization, rejecting a taken slug.
    async fn create(&self, organization: &Organization) -> Result<(), DomainError>;

    /// Find an organization by identifier.
    async fn find_by_id(&self, id: OrganizationId) -> Result<Option<Organization>, DomainError>;

    /// Find an organization by slug.
    async fn find_by_slug(&self, slug: &str) -> Result<Option<Organization>, DomainError>;

    /// Replace the stored organization.
    async fn update(&self, organization: &Organization) -> Result<(), DomainError>;

    /// Delete an organization and its memberships and invitations.
    async fn delete(&self, id: OrganizationId) -> Result<(), DomainError>;

    /// Every organization.
    async fn list(&self) -> Result<Vec<Organization>, DomainError>;

    /// Add a member, rejecting a duplicate.
    async fn add_member(&self, membership: &Membership) -> Result<(), DomainError>;

    /// Replace a member's role.
    async fn update_member(&self, membership: &Membership) -> Result<(), DomainError>;

    /// Remove a member, reporting whether they were one.
    async fn remove_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<bool, DomainError>;

    /// Every member of an organization.
    async fn list_members(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Membership>, DomainError>;

    /// A user's membership in one organization.
    async fn find_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<Option<Membership>, DomainError>;

    /// Every membership of a user, across organizations.
    async fn memberships_of_user(&self, user_id: UserId) -> Result<Vec<Membership>, DomainError>;

    /// Store an invitation, rejecting one for an existing member or a pending
    /// duplicate.
    async fn create_invitation(&self, invitation: &Invitation) -> Result<(), DomainError>;

    /// Find an invitation by identifier.
    async fn find_invitation(&self, id: InvitationId) -> Result<Option<Invitation>, DomainError>;

    /// Replace the stored invitation.
    async fn update_invitation(&self, invitation: &Invitation) -> Result<(), DomainError>;

    /// Every invitation of an organization.
    async fn list_invitations(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Invitation>, DomainError>;

    /// Every pending invitation addressed to an email.
    async fn invitations_for_email(&self, email: &str) -> Result<Vec<Invitation>, DomainError>;
}

/// The users a database-backed adapter needs rows for before a membership or
/// invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed {
    /// The user who joins organizations in the contract cases.
    pub user: UserId,
}

/// Run the [`OrganizationRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn OrganizationRepository>, Seed)>,
{
    let (repository, _) = build().await;
    creates_and_finds(repository.as_ref()).await;

    let (repository, _) = build().await;
    rejects_a_duplicate_slug(repository.as_ref()).await;

    let (repository, seed) = build().await;
    manages_members(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    manages_invitations(repository.as_ref(), seed).await;
}

fn organization(slug: &str, name: &str) -> Organization {
    Organization::new(OrganizationId::new(), slug, name, None).expect("valid organization")
}

fn membership(organization_id: OrganizationId, user_id: UserId) -> Membership {
    Membership::new(
        organization_id,
        user_id,
        crate::organization::MemberRole::Member,
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    )
}

async fn creates_and_finds(repository: &dyn OrganizationRepository) {
    let stored = organization("acme", "Acme");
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
            .find_by_slug("acme")
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn rejects_a_duplicate_slug(repository: &dyn OrganizationRepository) {
    let first = organization("shared", "First");
    let second = organization("shared", "Second");
    repository.create(&first).await.expect("create succeeds");

    let error = repository
        .create(&second)
        .await
        .expect_err("the slug is taken");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn manages_members(repository: &dyn OrganizationRepository, seed: Seed) {
    let stored = organization("members", "Members");
    repository.create(&stored).await.expect("create succeeds");
    let member = membership(stored.id(), seed.user);
    repository.add_member(&member).await.expect("add succeeds");

    let error = repository
        .add_member(&member)
        .await
        .expect_err("duplicate membership");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    assert_eq!(
        repository
            .list_members(stored.id())
            .await
            .expect("list succeeds"),
        vec![member.clone()]
    );
    assert_eq!(
        repository
            .memberships_of_user(seed.user)
            .await
            .expect("list succeeds"),
        vec![member]
    );

    assert!(
        repository
            .remove_member(stored.id(), seed.user)
            .await
            .expect("remove succeeds")
    );
    assert!(
        repository
            .find_member(stored.id(), seed.user)
            .await
            .expect("lookup succeeds")
            .is_none()
    );
}

async fn manages_invitations(repository: &dyn OrganizationRepository, seed: Seed) {
    let stored = organization("invites", "Invites");
    repository.create(&stored).await.expect("create succeeds");
    let invitation = Invitation::new(
        InvitationId::new(),
        stored.id(),
        "invitee@example.com",
        crate::organization::MemberRole::Member,
        seed.user,
        "2026-12-16T10:00:00Z".parse().expect("valid instant"),
    );
    repository
        .create_invitation(&invitation)
        .await
        .expect("create succeeds");

    assert_eq!(
        repository
            .find_invitation(invitation.id())
            .await
            .expect("lookup succeeds"),
        Some(invitation.clone())
    );
    assert_eq!(
        repository
            .list_invitations(stored.id())
            .await
            .expect("list succeeds"),
        vec![invitation.clone()]
    );
    assert_eq!(
        repository
            .invitations_for_email("invitee@example.com")
            .await
            .expect("list succeeds"),
        vec![invitation]
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryOrganizationRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let seed = Seed {
                user: UserId::new(),
            };
            let repository: Arc<dyn OrganizationRepository> =
                Arc::new(InMemoryOrganizationRepository::default());
            (repository, seed)
        })
        .await;
    }
}
