//! Contract scenarios for `ApiKeyService` over the in-memory fakes.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Arc;

use app_api_keys::{ApiKeyService, AuthError, SecretHasher, Sha256SecretHasher};
use domain_access::fakes::InMemoryRoleRepository;
use domain_access::{Permission, Role, RoleRepository};
use domain_api_keys::fakes::InMemoryApiKeyRepository;
use domain_api_keys::{ApiKeyRepository, KeyOwner};
use domain_organizations::fakes::InMemoryOrganizationRepository;
use domain_organizations::{MemberRole, Membership, Organization, OrganizationRepository};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::{Clock, FixedClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, OrganizationId, RoleId, UserId};

fn at(text: &str) -> Timestamp {
    text.parse().expect("a valid timestamp")
}

fn scope(perms: &[Permission]) -> BTreeSet<Permission> {
    perms.iter().copied().collect()
}

fn ip(text: &str) -> IpAddr {
    text.parse().expect("a valid ip")
}

#[derive(Clone)]
struct Harness {
    service: ApiKeyService,
    keys: Arc<InMemoryApiKeyRepository>,
    users: Arc<InMemoryUserRepository>,
    roles: Arc<InMemoryRoleRepository>,
    orgs: Arc<InMemoryOrganizationRepository>,
    clock: Arc<FixedClock>,
    activity: Arc<domain_operations::fakes::InMemoryActivityRepository>,
}

impl Harness {
    fn new() -> Self {
        let keys = Arc::new(InMemoryApiKeyRepository::default());
        let users = Arc::new(InMemoryUserRepository::default());
        let roles = Arc::new(InMemoryRoleRepository::default());
        let orgs = Arc::new(InMemoryOrganizationRepository::default());
        let clock = Arc::new(FixedClock::new(at("2026-12-16T10:00:00Z")));
        let activity = Arc::new(domain_operations::fakes::InMemoryActivityRepository::default());
        let service = ApiKeyService::new(
            keys.clone(),
            users.clone(),
            roles.clone(),
            orgs.clone(),
            clock.clone() as Arc<dyn Clock>,
            Arc::new(Sha256SecretHasher),
            Arc::new(app_operations::ActivityService::new(
                activity.clone(),
                clock.clone() as Arc<dyn Clock>,
            )),
        );
        Self {
            service,
            keys,
            users,
            roles,
            orgs,
            clock,
            activity,
        }
    }

    async fn user(&self, email: &str) -> UserId {
        let user = User::new(
            UserId::new(),
            Email::from_str(email).expect("a valid email"),
            PasswordHash::from_encoded("hash").expect("a valid encoding"),
            false,
        );
        let id = user.id();
        self.users.create(&user).await.expect("insert the user");
        id
    }

    /// Grant `perms` to `user` through a fresh role; returns the role id.
    async fn grant(&self, user: UserId, perms: &[Permission]) -> RoleId {
        let id = RoleId::new();
        let role = Role::new(id, format!("role-{id}"), scope(perms), None).expect("a valid role");
        self.roles.create(&role).await.expect("insert the role");
        self.roles.assign(user, id).await.expect("assign the role");
        id
    }

    /// Remove every permission from `user` by deleting the role.
    async fn revoke_all_permissions(&self, role: RoleId) {
        self.roles.delete(role).await.expect("delete the role");
    }

    async fn org_with(&self, slug: &str, member: UserId, role: MemberRole) -> OrganizationId {
        let org = Organization::new(OrganizationId::new(), slug, "Acme", None)
            .expect("a valid organization");
        let id = org.id();
        self.orgs
            .create(&org)
            .await
            .expect("insert the organization");
        let membership = Membership::new(id, member, role, at("2026-12-16T10:00:00Z"));
        self.orgs
            .add_member(&membership)
            .await
            .expect("add the member");
        id
    }

    async fn personal_key(&self, actor: UserId, perms: &[Permission]) -> (ApiKeyId, String) {
        let (key, secret) = self
            .service
            .create(
                actor,
                KeyOwner::User(actor),
                "ci",
                scope(perms),
                None,
                Vec::new(),
            )
            .await
            .expect("create the key");
        (key.id(), secret)
    }
}

#[tokio::test]
async fn secret_is_shown_once_and_only_its_hash_is_stored() {
    let h = Harness::new();
    let user = h.user("a@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;

    let (key, secret) = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "deploy",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect("create the key");

    assert!(
        secret.starts_with("leaf_"),
        "unexpected secret shape: {secret}"
    );
    assert_eq!(secret.len(), 48);
    assert_eq!(&secret[..8], key.prefix());
    assert_ne!(key.secret_hash(), secret);
    assert!(Sha256SecretHasher.verify(&secret, key.secret_hash()));

    let stored = h
        .keys
        .find_by_id(key.id())
        .await
        .expect("read the key")
        .expect("the key is stored");
    assert!(!format!("{stored:?}").contains(&secret));

    let listed = h
        .service
        .list(KeyOwner::User(user))
        .await
        .expect("list the keys");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "deploy");
    assert_eq!(listed[0].prefix, key.prefix());
    assert_eq!(listed[0].scope, scope(&[Permission::ServerList]));
    assert!(!format!("{:?}", listed[0]).contains(&secret));
    assert!(!format!("{:?}", listed[0]).contains(key.secret_hash()));
}

#[tokio::test]
async fn valid_key_authenticates_and_advances_last_used() {
    let h = Harness::new();
    let user = h.user("b@example.com").await;
    h.grant(user, &[Permission::ServerList, Permission::ServerView])
        .await;
    let (id, secret) = h
        .personal_key(user, &[Permission::ServerList, Permission::ServerView])
        .await;

    h.clock.advance(60);
    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("authenticate with the key");

    assert_eq!(auth.owner, KeyOwner::User(user));
    assert!(auth.effective_scope.allows(Permission::ServerList));
    assert!(auth.effective_scope.allows(Permission::ServerView));
    assert_eq!(auth.key.last_used_at(), Some(at("2026-12-16T10:01:00Z")));

    let stored = h.keys.find_by_id(id).await.expect("read").expect("stored");
    assert_eq!(stored.last_used_at(), Some(at("2026-12-16T10:01:00Z")));
}

#[tokio::test]
async fn unknown_malformed_and_wrong_secrets_are_unauthenticated() {
    let h = Harness::new();
    let user = h.user("c@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (_id, secret) = h.personal_key(user, &[Permission::ServerList]).await;

    for presented in [
        "",
        "leaf_x",
        "not-a-key",
        "leaf_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    ] {
        let err = h
            .service
            .authenticate(presented, ip("203.0.113.1"))
            .await
            .expect_err("must refuse");
        assert_eq!(err, AuthError::Unauthenticated, "secret: {presented}");
    }
    // Untouched key is still not usable by a neighbouring secret.
    assert_ne!(secret, "leaf_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
}

#[tokio::test]
async fn revoked_key_is_unauthenticated() {
    let h = Harness::new();
    let user = h.user("d@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (id, secret) = h.personal_key(user, &[Permission::ServerList]).await;

    let revoked = h.service.revoke(user, id).await.expect("revoke");
    assert!(revoked.is_revoked());

    let err = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect_err("revoked key must refuse");
    assert_eq!(err, AuthError::Unauthenticated);
}

#[tokio::test]
async fn expired_key_is_unauthenticated() {
    let h = Harness::new();
    let user = h.user("e@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let expiry = at("2026-12-16T11:00:00Z");
    let (_key, secret) = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "temp",
            scope(&[Permission::ServerList]),
            Some(expiry),
            Vec::new(),
        )
        .await
        .expect("create the key");

    // Before expiry it works; at expiry it does not.
    h.service
        .authenticate_at(&secret, at("2026-12-16T10:59:59Z"), ip("203.0.113.1"))
        .await
        .expect("still valid");
    let err = h
        .service
        .authenticate_at(&secret, expiry, ip("203.0.113.1"))
        .await
        .expect_err("expired key must refuse");
    assert_eq!(err, AuthError::Unauthenticated);

    h.clock.advance(3601);
    let err = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect_err("expired key must refuse via the clock");
    assert_eq!(err, AuthError::Unauthenticated);
}

#[tokio::test]
async fn ip_outside_allowlist_is_forbidden_not_unauthenticated() {
    let h = Harness::new();
    let user = h.user("f@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (_key, secret) = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "office",
            scope(&[Permission::ServerList]),
            None,
            vec!["203.0.113.10".to_string()],
        )
        .await
        .expect("create the key");

    let err = h
        .service
        .authenticate(&secret, ip("198.51.100.9"))
        .await
        .expect_err("outside the allowlist must refuse");
    assert_eq!(err, AuthError::Forbidden);

    h.service
        .authenticate(&secret, ip("203.0.113.10"))
        .await
        .expect("inside the allowlist");
}

#[tokio::test]
async fn granting_a_permission_the_actor_lacks_is_forbidden() {
    let h = Harness::new();
    let user = h.user("g@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;

    let err = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "escalation",
            scope(&[Permission::ServerUpdate]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("escalation must refuse");
    assert_eq!(err, DomainError::Forbidden);
}

#[tokio::test]
async fn owner_losing_a_permission_shrinks_the_effective_scope() {
    let h = Harness::new();
    let user = h.user("h@example.com").await;
    let write_role = h
        .grant(user, &[Permission::ServerList, Permission::ServerUpdate])
        .await;
    let (_id, secret) = h
        .personal_key(user, &[Permission::ServerList, Permission::ServerUpdate])
        .await;

    // The owner loses server write after the key was issued.
    h.revoke_all_permissions(write_role).await;
    h.grant(user, &[Permission::ServerList]).await;

    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("the key still authenticates");
    assert!(auth.effective_scope.allows(Permission::ServerList));
    assert!(
        !auth.effective_scope.allows(Permission::ServerUpdate),
        "a read-only effective scope must refuse writes downstream"
    );
}

#[tokio::test]
async fn read_only_key_scope_refuses_write_permissions() {
    let h = Harness::new();
    let user = h.user("i@example.com").await;
    h.grant(user, &[Permission::ServerList, Permission::ServerUpdate])
        .await;
    let (_id, secret) = h.personal_key(user, &[Permission::ServerList]).await;

    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("authenticate");
    assert!(auth.effective_scope.allows(Permission::ServerList));
    assert!(!auth.effective_scope.allows(Permission::ServerUpdate));
}

#[tokio::test]
async fn organization_owner_creates_an_organization_key() {
    let h = Harness::new();
    let owner = h.user("owner@example.com").await;
    h.grant(owner, &[Permission::ServerList]).await;
    let org = h.org_with("acme", owner, MemberRole::Owner).await;

    let (key, secret) = h
        .service
        .create(
            owner,
            KeyOwner::Organization(org),
            "org-ci",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect("the org owner creates a key");
    assert_eq!(key.owner(), KeyOwner::Organization(org));
    assert_eq!(key.created_by(), owner);

    let listed = h
        .service
        .list(KeyOwner::Organization(org))
        .await
        .expect("list org keys");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].owner, KeyOwner::Organization(org));

    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("the org key authenticates");
    assert_eq!(auth.owner, KeyOwner::Organization(org));
    assert!(auth.effective_scope.allows(Permission::ServerList));
}

#[tokio::test]
async fn regular_member_cannot_manage_organization_keys() {
    let h = Harness::new();
    let owner = h.user("boss@example.com").await;
    h.grant(owner, &[Permission::ServerList]).await;
    let org = h.org_with("acme", owner, MemberRole::Owner).await;

    let member = h.user("member@example.com").await;
    h.grant(member, &[Permission::ServerList]).await;
    h.orgs
        .add_member(&Membership::new(
            org,
            member,
            MemberRole::Member,
            at("2026-12-16T10:00:00Z"),
        ))
        .await
        .expect("add the member");

    let err = h
        .service
        .create(
            member,
            KeyOwner::Organization(org),
            "member-key",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("a regular member must not create org keys");
    assert_eq!(err, DomainError::Forbidden);

    // The owner creates one; the member still cannot revoke it.
    let (key, _secret) = h
        .service
        .create(
            owner,
            KeyOwner::Organization(org),
            "org-key",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect("the owner creates a key");
    let err = h
        .service
        .revoke(member, key.id())
        .await
        .expect_err("a regular member must not revoke org keys");
    assert_eq!(err, DomainError::Forbidden);
}

#[tokio::test]
async fn outsider_cannot_create_an_organization_key() {
    let h = Harness::new();
    let owner = h.user("boss2@example.com").await;
    let org = h.org_with("globex", owner, MemberRole::Owner).await;
    let outsider = h.user("out@example.com").await;
    h.grant(outsider, &[Permission::ServerList]).await;

    let err = h
        .service
        .create(
            outsider,
            KeyOwner::Organization(org),
            "sneaky",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("an outsider must not create org keys");
    assert_eq!(err, DomainError::Forbidden);
}

#[tokio::test]
async fn organization_key_is_bounded_by_its_creator() {
    let h = Harness::new();
    let owner = h.user("creator@example.com").await;
    h.grant(owner, &[Permission::ServerList]).await;
    let org = h.org_with("initech", owner, MemberRole::Admin).await;

    // The creator never held server write, so the scope is refused.
    let err = h
        .service
        .create(
            owner,
            KeyOwner::Organization(org),
            "toowide",
            scope(&[Permission::ServerUpdate]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("scope beyond the creator must refuse");
    assert_eq!(err, DomainError::Forbidden);

    // Granted now, lost later: the issued key loses it too.
    let write_role = h.grant(owner, &[Permission::ServerUpdate]).await;
    let (_key, secret) = h
        .service
        .create(
            owner,
            KeyOwner::Organization(org),
            "org-write",
            scope(&[Permission::ServerUpdate]),
            None,
            Vec::new(),
        )
        .await
        .expect("the creator creates the key while holding the permission");
    h.revoke_all_permissions(write_role).await;

    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("the org key still authenticates");
    assert!(
        !auth.effective_scope.allows(Permission::ServerUpdate),
        "the creator losing the permission shrinks the org key"
    );
}

#[tokio::test]
async fn admin_lists_and_revokes_any_key() {
    let h = Harness::new();
    let user = h.user("victim@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (id, secret) = h.personal_key(user, &[Permission::ServerList]).await;

    let admin = h.user("admin@example.com").await;
    h.grant(admin, &[Permission::ApiKeyList, Permission::ApiKeyDelete])
        .await;

    let all = h
        .service
        .list_all(admin)
        .await
        .expect("the admin lists all");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, id);
    assert_eq!(all[0].owner, KeyOwner::User(user));

    let revoked = h
        .service
        .revoke(admin, id)
        .await
        .expect("the admin revokes");
    assert!(revoked.is_revoked());
    let err = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect_err("a key revoked by an admin must refuse");
    assert_eq!(err, AuthError::Unauthenticated);

    let plain = h.user("plain@example.com").await;
    let err = h
        .service
        .list_all(plain)
        .await
        .expect_err("a non-admin must not list every key");
    assert_eq!(err, DomainError::Forbidden);
}

#[tokio::test]
async fn a_stranger_cannot_revoke_a_personal_key() {
    let h = Harness::new();
    let user = h.user("mine@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (id, secret) = h.personal_key(user, &[Permission::ServerList]).await;

    let stranger = h.user("stranger@example.com").await;
    h.grant(stranger, &[Permission::ServerList]).await;
    let err = h
        .service
        .revoke(stranger, id)
        .await
        .expect_err("a stranger must not revoke");
    assert_eq!(err, DomainError::Forbidden);

    h.service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("the key still works");
}

#[tokio::test]
async fn creating_a_key_for_another_user_needs_api_key_create() {
    let h = Harness::new();
    let target = h.user("target@example.com").await;
    h.grant(target, &[Permission::ServerList]).await;
    let actor = h.user("actor@example.com").await;
    h.grant(actor, &[Permission::ServerList]).await;

    let err = h
        .service
        .create(
            actor,
            KeyOwner::User(target),
            "for-other",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("creating for another user needs ApiKeyCreate");
    assert_eq!(err, DomainError::Forbidden);

    // With ApiKeyCreate the admin may issue it, bounded by the target at use.
    h.grant(actor, &[Permission::ApiKeyCreate]).await;
    let (key, secret) = h
        .service
        .create(
            actor,
            KeyOwner::User(target),
            "for-other",
            scope(&[Permission::ServerList]),
            None,
            Vec::new(),
        )
        .await
        .expect("an ApiKeyCreate holder may issue the key");
    assert_eq!(key.created_by(), actor);
    let auth = h
        .service
        .authenticate(&secret, ip("203.0.113.1"))
        .await
        .expect("authenticate");
    assert_eq!(auth.owner, KeyOwner::User(target));
    assert!(auth.effective_scope.allows(Permission::ServerList));
}

#[tokio::test]
async fn blank_name_malformed_ip_and_past_expiry_are_validation_errors() {
    let h = Harness::new();
    let user = h.user("valid@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;

    let err = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "  ",
            scope(&[]),
            None,
            Vec::new(),
        )
        .await
        .expect_err("a blank name must refuse");
    assert!(matches!(err, DomainError::Validation { .. }), "{err}");

    let err = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "bad-ip",
            scope(&[]),
            None,
            vec!["999.1.1.1".to_string()],
        )
        .await
        .expect_err("a malformed allowlist entry must refuse");
    assert!(matches!(err, DomainError::Validation { .. }), "{err}");

    let past = at("2026-12-16T10:00:00Z") - SignedDuration::from_secs(1);
    let err = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "late",
            scope(&[]),
            Some(past),
            Vec::new(),
        )
        .await
        .expect_err("a past expiry must refuse");
    assert!(matches!(err, DomainError::Validation { .. }), "{err}");
}

#[tokio::test]
async fn revoking_a_missing_key_is_not_found() {
    let h = Harness::new();
    let user = h.user("ghost@example.com").await;
    let err = h
        .service
        .revoke(user, ApiKeyId::new())
        .await
        .expect_err("a missing key must refuse");
    assert!(matches!(err, DomainError::NotFound { .. }), "{err}");
}

#[tokio::test]
async fn secrets_are_distinct_per_key() {
    let h = Harness::new();
    let user = h.user("twice@example.com").await;
    h.grant(user, &[Permission::ServerList]).await;
    let (_a, first) = h.personal_key(user, &[Permission::ServerList]).await;
    let (_b, second) = h.personal_key(user, &[Permission::ServerList]).await;
    assert_ne!(first, second);
    assert!(Sha256SecretHasher.verify(&first, &Sha256SecretHasher.hash(&first)));
}

#[tokio::test]
async fn creating_and_revoking_a_key_records_activity_with_actor_and_subject() {
    use domain_operations::{ActivityFilter, ActivityRepository as _};

    let h = Harness::new();
    let user = h.user("activity@example.com").await;
    let (key, _) = h
        .service
        .create(
            user,
            KeyOwner::User(user),
            "ci",
            BTreeSet::new(),
            None,
            Vec::new(),
        )
        .await
        .expect("created");
    h.service.revoke(user, key.id()).await.expect("revoked");

    let records = h
        .activity
        .list(&ActivityFilter::default())
        .await
        .expect("listed");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].event(), "token:create");
    assert_eq!(records[0].actor(), Some(user));
    assert_eq!(
        records[0].subjects(),
        &[domain_operations::ActivitySubject::user(user)]
    );
    assert_eq!(records[0].properties()["prefix"], key.prefix());
    assert_eq!(records[1].event(), "token:revoke");
    assert_eq!(records[1].actor(), Some(user));
    assert_eq!(
        records[1].subjects(),
        &[domain_operations::ActivitySubject::user(user)]
    );
}
