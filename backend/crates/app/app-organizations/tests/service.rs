//! `OrganizationService` behaviour over the in-memory fakes.

use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_organizations::{
    InMemoryActiveOrganizationStore, OrganizationResources, OrganizationService,
};
use async_trait::async_trait;
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, FieldChange,
    SubjectType,
};
use domain_organizations::MemberRole;
use domain_organizations::fakes::InMemoryOrganizationRepository;
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::clock::{Clock, FixedClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{OrganizationId, UserId};
use serde_json::json;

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
    audit: AuditContract,
}

fn harness() -> Harness {
    let organizations = Arc::new(InMemoryOrganizationRepository::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let clock = Arc::new(FixedClock::new(
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    ));
    let resources = Arc::new(FakeResources::new(false));
    let active = Arc::new(InMemoryActiveOrganizationStore::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let service = OrganizationService::new(
        organizations.clone(),
        users.clone(),
        clock.clone(),
        resources.clone(),
        active.clone(),
        audit.sink.clone(),
    );
    Harness {
        service,
        clock,
        users,
        resources,
        active,
        organizations,
        audit,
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
        .update(owner, &organization)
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
        .delete(owner, org_id)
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
    let (org_id, owner) = org_with_owner(&harness, "has-servers").await;
    harness.resources.set_owns_servers(true);
    let refused = harness.service.delete(owner, org_id).await;
    assert!(
        matches!(refused, Err(DomainError::Conflict(_))),
        "{refused:?}"
    );
    harness.resources.set_owns_servers(false);
    harness
        .service
        .delete(owner, org_id)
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
        harness.audit.sink.clone(),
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

async fn audit_entries(harness: &Harness) -> Vec<AuditEntry> {
    harness
        .audit
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query succeeds")
        .into_entries()
}

fn has_subject(entry: &AuditEntry, kind: SubjectType, id: &str) -> bool {
    entry
        .subjects()
        .iter()
        .any(|subject| subject.kind() == kind && subject.id() == id)
}

#[tokio::test]
async fn create_records_an_organization_created_entry() {
    let harness = harness();
    let creator = seed_user(&harness.users, "creator@example.com").await;
    let organization = harness
        .service
        .create(creator, "audit-org", "Audit Org", None)
        .await
        .expect("create succeeds");

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::OrganizationCreated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(creator));
    assert_eq!(entry.organization_id(), Some(organization.id()));
    assert!(has_subject(
        entry,
        SubjectType::Organization,
        &organization.id().to_string()
    ));
    assert!(has_subject(entry, SubjectType::User, &creator.to_string()));
    assert_eq!(entry.properties()["slug"], json!("audit-org"));
    assert_eq!(entry.properties()["owner_id"], json!(creator.to_string()));
    assert_eq!(entry.properties()["role"], json!("owner"));
}

#[tokio::test]
async fn update_records_field_changes_and_unchanged_save_is_suppressed() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-update").await;
    let mut organization = harness.service.get(org_id).await.expect("get succeeds");

    harness
        .service
        .update(owner, &organization)
        .await
        .expect("unchanged save succeeds");
    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].event(), AuditEvent::OrganizationCreated);

    organization.rename("Renamed").expect("valid name");
    organization.set_slug("renamed-slug").expect("valid slug");
    organization.set_logo(Some("new-logo.png".to_owned()));
    harness
        .service
        .update(owner, &organization)
        .await
        .expect("update succeeds");

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 2);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::OrganizationUpdated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(owner));
    assert_eq!(entry.organization_id(), Some(org_id));
    assert!(has_subject(
        entry,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    let fields: Vec<&str> = entry.changes().iter().map(FieldChange::field).collect();
    assert_eq!(fields, vec!["name", "slug", "logo"]);
    let name = entry
        .changes()
        .iter()
        .find(|change| change.field() == "name")
        .expect("name changed");
    assert_eq!(name.previous(), Some(&json!("Acme")));
    assert_eq!(name.current(), Some(&json!("Renamed")));
    let slug = entry
        .changes()
        .iter()
        .find(|change| change.field() == "slug")
        .expect("slug changed");
    assert_eq!(slug.previous(), Some(&json!("audit-update")));
    assert_eq!(slug.current(), Some(&json!("renamed-slug")));
    let logo = entry
        .changes()
        .iter()
        .find(|change| change.field() == "logo")
        .expect("logo changed");
    assert_eq!(logo.previous(), None);
    assert_eq!(logo.current(), Some(&json!("new-logo.png")));
}

#[tokio::test]
async fn delete_records_organization_deleted() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-delete").await;
    harness
        .service
        .delete(owner, org_id)
        .await
        .expect("delete succeeds");

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 2);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::OrganizationDeleted);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(owner));
    assert_eq!(entry.organization_id(), Some(org_id));
    assert!(has_subject(
        entry,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert_eq!(entry.properties()["slug"], json!("audit-delete"));
    assert_eq!(entry.properties()["name"], json!("Acme"));
}

#[tokio::test]
async fn member_lifecycle_records_entries_and_unchanged_role_save_is_suppressed() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-members").await;
    let member = seed_user(&harness.users, "member@example.com").await;

    harness
        .service
        .add_member(owner, org_id, member, MemberRole::Member)
        .await
        .expect("add member");
    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 2);
    let added = &entries[0];
    assert_eq!(added.event(), AuditEvent::OrganizationMemberAdded);
    assert_eq!(added.outcome(), AuditOutcome::Success);
    assert_eq!(added.actor_user_id(), Some(owner));
    assert_eq!(added.organization_id(), Some(org_id));
    assert!(has_subject(
        added,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(added, SubjectType::User, &member.to_string()));
    assert_eq!(added.properties()["role"], json!("member"));

    harness
        .service
        .update_member_role(owner, org_id, member, MemberRole::Admin)
        .await
        .expect("role change");
    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 3);
    let changed = &entries[0];
    assert_eq!(changed.event(), AuditEvent::OrganizationMemberRoleChanged);
    assert_eq!(changed.outcome(), AuditOutcome::Success);
    assert_eq!(changed.actor_user_id(), Some(owner));
    assert_eq!(changed.organization_id(), Some(org_id));
    assert!(has_subject(
        changed,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(changed, SubjectType::User, &member.to_string()));
    let role_change = changed
        .changes()
        .iter()
        .find(|change| change.field() == "role")
        .expect("role changed");
    assert_eq!(role_change.previous(), Some(&json!("member")));
    assert_eq!(role_change.current(), Some(&json!("admin")));
    assert_eq!(changed.properties()["previous_role"], json!("member"));
    assert_eq!(changed.properties()["role"], json!("admin"));

    harness
        .service
        .update_member_role(owner, org_id, member, MemberRole::Admin)
        .await
        .expect("unchanged role save succeeds");
    assert_eq!(audit_entries(&harness).await.len(), 3);

    harness
        .service
        .remove_member(owner, org_id, member)
        .await
        .expect("remove member");
    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 4);
    let removed = &entries[0];
    assert_eq!(removed.event(), AuditEvent::OrganizationMemberRemoved);
    assert_eq!(removed.outcome(), AuditOutcome::Success);
    assert_eq!(removed.actor_user_id(), Some(owner));
    assert_eq!(removed.organization_id(), Some(org_id));
    assert!(has_subject(
        removed,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(removed, SubjectType::User, &member.to_string()));
    assert_eq!(removed.properties()["role"], json!("admin"));
}

#[tokio::test]
async fn invitation_send_and_accept_are_recorded() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-invites").await;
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

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 2);
    let sent = &entries[0];
    assert_eq!(sent.event(), AuditEvent::OrganizationInvitationSent);
    assert_eq!(sent.outcome(), AuditOutcome::Success);
    assert_eq!(sent.actor_user_id(), Some(owner));
    assert_eq!(sent.organization_id(), Some(org_id));
    assert!(has_subject(
        sent,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(
        sent,
        SubjectType::Invitation,
        &invitation.id().to_string()
    ));
    assert!(has_subject(sent, SubjectType::User, &invited.to_string()));
    assert_eq!(sent.properties()["email"], json!("invited@example.com"));
    assert_eq!(sent.properties()["role"], json!("admin"));
    assert_eq!(
        sent.properties()["invitation_id"],
        json!(invitation.id().to_string())
    );

    harness
        .service
        .accept_invitation(invited, &email("invited@example.com"), invitation.id())
        .await
        .expect("accept succeeds");
    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 3);
    let accepted = &entries[0];
    assert_eq!(accepted.event(), AuditEvent::OrganizationInvitationAccepted);
    assert_eq!(accepted.outcome(), AuditOutcome::Success);
    assert_eq!(accepted.actor_user_id(), Some(invited));
    assert_eq!(accepted.organization_id(), Some(org_id));
    assert!(has_subject(
        accepted,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(
        accepted,
        SubjectType::User,
        &invited.to_string()
    ));
    assert!(has_subject(
        accepted,
        SubjectType::Invitation,
        &invitation.id().to_string()
    ));
    assert_eq!(accepted.properties()["email"], json!("invited@example.com"));
    assert_eq!(accepted.properties()["role"], json!("admin"));
}

#[tokio::test]
async fn invitation_rejection_is_recorded() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-rejects").await;
    let rejectee = seed_user(&harness.users, "rejectee@example.com").await;
    let invitation = harness
        .service
        .invite(
            owner,
            org_id,
            &email("rejectee@example.com"),
            MemberRole::Member,
        )
        .await
        .expect("invite succeeds");
    harness
        .service
        .reject_invitation(rejectee, &email("rejectee@example.com"), invitation.id())
        .await
        .expect("reject succeeds");

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 3);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::OrganizationInvitationRejected);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(rejectee));
    assert_eq!(entry.organization_id(), Some(org_id));
    assert!(has_subject(
        entry,
        SubjectType::Organization,
        &org_id.to_string()
    ));
    assert!(has_subject(entry, SubjectType::User, &rejectee.to_string()));
    assert!(has_subject(
        entry,
        SubjectType::Invitation,
        &invitation.id().to_string()
    ));
    assert_eq!(entry.properties()["email"], json!("rejectee@example.com"));
    assert_eq!(entry.properties()["role"], json!("member"));
}

#[tokio::test]
async fn expired_invitation_is_recorded_with_a_system_actor() {
    let harness = harness();
    let (org_id, owner) = org_with_owner(&harness, "audit-expiry").await;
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

    let entries = audit_entries(&harness).await;
    assert_eq!(entries.len(), 3);
    let expired = &entries[0];
    assert_eq!(expired.event(), AuditEvent::OrganizationInvitationExpired);
    assert_eq!(expired.outcome(), AuditOutcome::Denied);
    assert_eq!(expired.actor().kind(), "system");
    assert_eq!(expired.actor().role(), Some("invitation-expired"));
    assert_eq!(expired.actor_user_id(), None);
    assert_eq!(expired.organization_id(), Some(org_id));
    assert!(has_subject(
        expired,
        SubjectType::Invitation,
        &invitation.id().to_string()
    ));
    assert_eq!(expired.properties()["email"], json!("late@example.com"));
    assert_eq!(expired.properties()["role"], json!("member"));
}
