//! `OrganizationService` behaviour over the in-memory fakes.

use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_organizations::{
    InMemoryActiveOrganizationStore, OrganizationResources, OrganizationService,
};
use async_trait::async_trait;
use domain_organizations::MemberRole;
use domain_organizations::fakes::InMemoryOrganizationRepository;
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::clock::{Clock, FixedClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{OrganizationId, UserId};

struct FakeResources {
    owns: AtomicBool,
}

impl FakeResources {
    fn new(owns_servers: bool) -> Self {
        Self {
            owns: AtomicBool::new(owns_servers),
        }
    }
    fn set_owns_servers(&self, owns_servers: bool) {
        self.owns.store(owns_servers, Ordering::SeqCst);
    }
}

#[async_trait]
impl OrganizationResources for FakeResources {
    async fn owns_servers(&self, _organization_id: OrganizationId) -> Result<bool, DomainError> {
        Ok(self.owns.load(Ordering::SeqCst))
    }
}

struct Harness {
    service: OrganizationService,
    clock: Arc<FixedClock>,
    users: Arc<InMemoryUserRepository>,
    resources: Arc<FakeResources>,
    active: Arc<InMemoryActiveOrganizationStore>,
    organizations: Arc<InMemoryOrganizationRepository>,
}

fn harness() -> Harness {
    let organizations = Arc::new(InMemoryOrganizationRepository::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let clock = Arc::new(FixedClock::new(
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    ));
    let resources = Arc::new(FakeResources::new(false));
    let active = Arc::new(InMemoryActiveOrganizationStore::default());
    let service = OrganizationService::new(
        organizations.clone(),
        users.clone(),
        clock.clone(),
        resources.clone(),
        active.clone(),
    );
    Harness {
        service,
        clock,
        users,
        resources,
        active,
        organizations,
    }
}

fn email(text: &str) -> Email {
    Email::from_str(text).expect("valid email")
}

async fn seed_user(users: &InMemoryUserRepository, address: &str) -> UserId {
    let user = User::new(
        UserId::new(),
        email(address),
        PasswordHash::from_encoded("$argon2id$hash").expect("valid hash"),
        false,
    );
    let id = user.id();
    users.create(&user).await.expect("seed user");
    id
}

async fn org_with_owner(harness: &Harness, slug: &str) -> (OrganizationId, UserId) {
    let owner = seed_user(&harness.users, &format!("owner-{slug}@example.com")).await;
    let organization = harness
        .service
        .create(owner, slug, "Acme", None)
        .await
        .expect("create organization");
    (organization.id(), owner)
}

#[tokio::test]
async fn create_makes_the_creator_the_owner_and_rejects_a_duplicate_slug() {
    let harness = harness();
    let creator = UserId::new();
    let organization = harness
        .service
        .create(creator, "Acme-Team", "Acme", None)
        .await
        .expect("create succeeds");
    assert_eq!(organization.slug(), "acme-team");
    let members = harness
        .service
        .list_members(creator, organization.id())
        .await
        .expect("list members");
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].role(), MemberRole::Owner);
    let duplicate = harness
        .service
        .create(creator, "acme-team", "Other", None)
        .await;
    assert!(
        matches!(duplicate, Err(DomainError::Conflict(_))),
        "{duplicate:?}"
    );
}

#[tokio::test]
async fn update_and_delete_an_organization_without_servers() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "update-me").await;
    let mut organization = harness.service.get(org_id).await.expect("get succeeds");
    organization.rename("Renamed").expect("valid name");
    harness
        .service
        .update(&organization)
        .await
        .expect("update succeeds");
    assert_eq!(
        harness
            .service
            .get(org_id)
            .await
            .expect("get succeeds")
            .name(),
        "Renamed"
    );
    harness
        .service
        .delete(org_id)
        .await
        .expect("delete succeeds");
    assert!(matches!(
        harness.service.get(org_id).await,
        Err(DomainError::NotFound { .. })
    ));
    let _ = owner;
}

#[tokio::test]
async fn delete_is_refused_while_the_organization_owns_servers() {
    let harness = harness();
    let (org_id, _owner) = org_with_owner(&harness, "has-servers").await;
    harness.resources.set_owns_servers(true);
    let refused = harness.service.delete(org_id).await;
    assert!(
        matches!(refused, Err(DomainError::Conflict(_))),
        "{refused:?}"
    );
    harness.resources.set_owns_servers(false);
    harness
        .service
        .delete(org_id)
        .await
        .expect("delete succeeds once empty");
}

#[tokio::test]
async fn a_member_cannot_escalate_anyone_to_owner() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "escalation").await;
    let member = seed_user(&harness.users, "member@example.com").await;
    harness
        .service
        .add_member(owner, org_id, member, MemberRole::Member)
        .await
        .expect("owner adds a member");
    let escalate = harness
        .service
        .update_member_role(member, org_id, member, MemberRole::Owner)
        .await;
    assert!(
        matches!(escalate, Err(DomainError::Forbidden)),
        "{escalate:?}"
    );
    let grant_owner = harness
        .service
        .add_member(owner, org_id, UserId::new(), MemberRole::Owner)
        .await;
    let admin = seed_user(&harness.users, "admin@example.com").await;
    harness
        .service
        .add_member(owner, org_id, admin, MemberRole::Admin)
        .await
        .expect("owner adds an admin");
    let admin_grants_owner = harness
        .service
        .update_member_role(admin, org_id, member, MemberRole::Owner)
        .await;
    assert!(
        matches!(admin_grants_owner, Err(DomainError::Forbidden)),
        "{admin_grants_owner:?}"
    );
    grant_owner.expect("owner may grant owner");
}

#[tokio::test]
async fn owner_invites_and_the_invited_user_accepts_with_the_invited_role() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "invites").await;
    let invited = seed_user(&harness.users, "invited@example.com").await;
    let invitation = harness
        .service
        .invite(
            owner,
            org_id,
            &email("invited@example.com"),
            MemberRole::Admin,
        )
        .await
        .expect("invite succeeds");
    assert!(!invitation.is_accepted());
    let pending = harness
        .service
        .invitations_for_email(&email("invited@example.com"))
        .await
        .expect("list pending");
    assert_eq!(pending.len(), 1);
    let membership = harness
        .service
        .accept_invitation(invited, &email("invited@example.com"), invitation.id())
        .await
        .expect("accept succeeds");
    assert_eq!(membership.role(), MemberRole::Admin);
    let again = harness
        .service
        .accept_invitation(invited, &email("invited@example.com"), invitation.id())
        .await;
    assert!(matches!(again, Err(DomainError::Conflict(_))), "{again:?}");
}

#[tokio::test]
async fn an_expired_invitation_is_refused() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "expiry").await;
    let invited = seed_user(&harness.users, "late@example.com").await;
    let invitation = harness
        .service
        .invite(
            owner,
            org_id,
            &email("late@example.com"),
            MemberRole::Member,
        )
        .await
        .expect("invite succeeds");
    harness.clock.advance(8 * 24 * 3600);
    let refused = harness
        .service
        .accept_invitation(invited, &email("late@example.com"), invitation.id())
        .await;
    assert!(
        matches!(refused, Err(DomainError::Conflict(_))),
        "{refused:?}"
    );
    let pending = harness
        .service
        .invitations_for_email(&email("late@example.com"))
        .await
        .expect("list pending");
    assert_eq!(pending, Vec::new());
}

#[tokio::test]
async fn invitation_for_an_existing_member_or_a_pending_duplicate_is_refused() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "duplicates").await;
    let existing = seed_user(&harness.users, "existing@example.com").await;
    harness
        .service
        .add_member(owner, org_id, existing, MemberRole::Member)
        .await
        .expect("add member");
    let refused = harness
        .service
        .invite(
            owner,
            org_id,
            &email("existing@example.com"),
            MemberRole::Member,
        )
        .await;
    assert!(
        matches!(refused, Err(DomainError::Conflict(_))),
        "{refused:?}"
    );
    harness
        .service
        .invite(owner, org_id, &email("new@example.com"), MemberRole::Member)
        .await
        .expect("first invite succeeds");
    let duplicate = harness
        .service
        .invite(owner, org_id, &email("new@example.com"), MemberRole::Member)
        .await;
    assert!(
        matches!(duplicate, Err(DomainError::Conflict(_))),
        "{duplicate:?}"
    );
}

#[tokio::test]
async fn only_the_invited_address_may_accept_or_reject() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "address-check").await;
    let invited = seed_user(&harness.users, "right@example.com").await;
    let invitation = harness
        .service
        .invite(
            owner,
            org_id,
            &email("right@example.com"),
            MemberRole::Member,
        )
        .await
        .expect("invite succeeds");
    let wrong = harness
        .service
        .accept_invitation(invited, &email("wrong@example.com"), invitation.id())
        .await;
    assert!(matches!(wrong, Err(DomainError::Forbidden)), "{wrong:?}");
    harness
        .service
        .reject_invitation(invited, &email("right@example.com"), invitation.id())
        .await
        .expect("reject succeeds");
    let after_reject = harness
        .service
        .accept_invitation(invited, &email("right@example.com"), invitation.id())
        .await;
    assert!(
        matches!(after_reject, Err(DomainError::Conflict(_))),
        "{after_reject:?}"
    );
}

#[tokio::test]
async fn removing_a_member_revokes_their_access() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "removal").await;
    let member = seed_user(&harness.users, "gone@example.com").await;
    harness
        .service
        .add_member(owner, org_id, member, MemberRole::Member)
        .await
        .expect("add member");
    harness
        .service
        .remove_member(owner, org_id, member)
        .await
        .expect("remove member");
    let organizations = harness
        .service
        .organizations_of_user(member)
        .await
        .expect("list organizations");
    assert_eq!(organizations, Vec::new());
    let forbidden = harness.service.list_members(member, org_id).await;
    assert!(
        matches!(forbidden, Err(DomainError::Forbidden)),
        "{forbidden:?}"
    );
}

#[tokio::test]
async fn the_active_organization_requires_membership_and_persists() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "active-org").await;
    let outsider = UserId::new();
    let refused = harness
        .service
        .set_active_organization(outsider, org_id)
        .await;
    assert!(
        matches!(refused, Err(DomainError::Forbidden)),
        "{refused:?}"
    );
    harness
        .service
        .set_active_organization(owner, org_id)
        .await
        .expect("set active organization");
    assert_eq!(
        harness
            .service
            .active_organization(owner)
            .await
            .expect("read active"),
        Some(org_id)
    );
    let reloaded = OrganizationService::new(
        harness.organizations.clone(),
        harness.users.clone(),
        harness.clock.clone(),
        harness.resources.clone(),
        harness.active.clone(),
    );
    assert_eq!(
        reloaded
            .active_organization(owner)
            .await
            .expect("read active after reload"),
        Some(org_id)
    );
    let _ = harness.clock.now();
}

#[tokio::test]
async fn memberships_of_user_returns_each_membership_with_its_role() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "member-roles").await;

    let memberships = harness
        .service
        .memberships_of_user(owner)
        .await
        .expect("memberships are readable");

    assert_eq!(memberships.len(), 1);
    assert_eq!(memberships[0].organization_id(), org_id);
    assert_eq!(memberships[0].role(), MemberRole::Owner);
}
