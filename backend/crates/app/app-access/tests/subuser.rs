//! `SubuserService` over fakes: management, clamping, admin permissions, SFTP
//! revocation, access events, and the server permission catalog.

use std::collections::BTreeSet;
use std::sync::Arc;

use app_access::{Actor, ClientFeatures, SubuserService};
use app_auth::PasswordHasher;
use domain_access::fakes::{InMemoryAccessEvents, InMemorySubuserRepository, RecordingSftpRevoker};
use domain_access::{
    Permission, PermissionSet, Role, ServerPermission, ServerPermissionSet, SubuserRepository,
};
use domain_audit::fakes::in_memory_contract;
use domain_audit::{ActivityQuery, ActivityScope, AuditEvent, AuditRepository};
use domain_notifications::NotificationEvent;
use domain_notifications::fakes::RecordingNotifier;
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};

struct PlainHasher;

impl PasswordHasher for PlainHasher {
    fn hash(&self, password: &str) -> Result<PasswordHash, DomainError> {
        PasswordHash::from_encoded(format!("plain:{password}"))
    }

    fn verify(&self, password: &str, hash: &PasswordHash) -> bool {
        hash.as_str() == format!("plain:{password}")
    }
}

fn user(email: &str) -> User {
    User::new(
        UserId::new(),
        email.parse::<Email>().expect("valid email"),
        PasswordHash::from_encoded("plain:pw").expect("valid hash"),
        false,
    )
}

fn server(owner: UserId, node: NodeId) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "game".to_owned(),
        ServerKind::Game,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("ghcr.io/pelican/egg:latest")
            .build()
            .expect("valid spec"),
    )
    .expect("valid server")
}

fn actor_with(permissions: &[Permission], allowed_nodes: Option<BTreeSet<NodeId>>) -> Actor {
    let role = Role::new(
        RoleId::new(),
        "test-role",
        permissions.iter().copied().collect(),
        None,
    )
    .expect("valid role");
    Actor::new(
        UserId::new(),
        PermissionSet::from_roles(&[role]),
        allowed_nodes,
    )
}

struct SubuserFixture {
    service: SubuserService,
    subusers: Arc<InMemorySubuserRepository>,
    users: Arc<InMemoryUserRepository>,
    servers: Arc<InMemoryServerRepository>,
    revoker: Arc<RecordingSftpRevoker>,
    events: Arc<InMemoryAccessEvents>,
    notifier: Arc<RecordingNotifier>,
    activity: Arc<dyn AuditRepository>,
}

fn subuser_fixture() -> SubuserFixture {
    let subusers = Arc::new(InMemorySubuserRepository::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let revoker = Arc::new(RecordingSftpRevoker::default());
    let events = Arc::new(InMemoryAccessEvents::default());
    let notifier = Arc::new(RecordingNotifier::default());
    let contract = in_memory_contract();

    let clock: Arc<dyn leaf_kernel::clock::Clock> = Arc::new(leaf_kernel::clock::FixedClock::new(
        "2026-12-17T12:00:00Z".parse().expect("instant"),
    ));
    let service = SubuserService::new(
        subusers.clone(),
        users.clone(),
        servers.clone(),
        Arc::new(PlainHasher),
        revoker.clone(),
        events.clone(),
        Arc::new(app_access::RateLimiter::new(
            app_access::RateLimitPolicies::default(),
            clock,
        )),
        contract.sink.clone(),
    )
    .with_notifier(notifier.clone());

    SubuserFixture {
        service,
        subusers,
        users,
        servers,
        revoker,
        events,
        notifier,
        activity: contract.repository,
    }
}

#[tokio::test]
async fn add_existing_account_appears_in_the_subuser_list() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let entry = fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["file.read".to_owned()],
        )
        .await
        .expect("added");

    assert!(
        entry
            .subuser
            .permissions()
            .contains(ServerPermission::FileRead)
    );
    let listed = fixture
        .service
        .list(&Actor::regular(owner.id()), server.id())
        .await
        .expect("listed");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].email, "member@example.com");
    assert!(
        listed[0]
            .subuser
            .permissions()
            .contains(ServerPermission::FileRead)
    );
}

#[tokio::test]
async fn unknown_email_creates_a_regular_account() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    fixture.users.create(&owner).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let entry = fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            "newcomer@example.com",
            &[],
        )
        .await
        .expect("added");

    let created = fixture
        .users
        .find_by_email(&"newcomer@example.com".parse::<Email>().expect("valid"))
        .await
        .expect("lookup")
        .expect("account created");
    assert!(!created.is_admin());
    assert_eq!(entry.subuser.user_id(), created.id());
    assert!(
        entry
            .subuser
            .permissions()
            .contains(ServerPermission::WebsocketConnect)
    );
}

#[tokio::test]
async fn owner_cannot_be_added_as_subuser() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    fixture.users.create(&owner).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            owner.email().as_str(),
            &[],
        )
        .await
        .expect_err("owner excluded");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn self_edit_is_refused() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["user.update".to_owned()],
        )
        .await
        .expect("added");

    let error = fixture
        .service
        .update(
            &Actor::regular(member.id()),
            server.id(),
            member.id(),
            &["file.read".to_owned()],
        )
        .await
        .expect_err("self edit refused");

    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn duplicate_subuser_is_rejected() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let owner_actor = Actor::regular(owner.id());

    fixture
        .service
        .add(&owner_actor, server.id(), member.email().as_str(), &[])
        .await
        .expect("added");

    let error = fixture
        .service
        .add(&owner_actor, server.id(), member.email().as_str(), &[])
        .await
        .expect_err("duplicate rejected");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn manager_is_clamped_to_their_own_permissions() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let manager = user("manager@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&manager).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            manager.email().as_str(),
            &["user.create".to_owned(), "file.read".to_owned()],
        )
        .await
        .expect("added");

    let entry = fixture
        .service
        .add(
            &Actor::regular(manager.id()),
            server.id(),
            "invitee@example.com",
            &["backup.create".to_owned(), "file.read".to_owned()],
        )
        .await
        .expect("added");

    assert!(
        !entry
            .subuser
            .permissions()
            .contains(ServerPermission::BackupCreate)
    );
    assert!(
        entry
            .subuser
            .permissions()
            .contains(ServerPermission::FileRead)
    );
    assert!(
        entry
            .subuser
            .permissions()
            .contains(ServerPermission::WebsocketConnect)
    );
}

#[tokio::test]
async fn owner_grants_every_permission() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    fixture.users.create(&owner).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let all: Vec<String> = ServerPermission::ALL
        .iter()
        .map(|permission| permission.as_str().to_owned())
        .collect();

    let entry = fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            "everything@example.com",
            &all,
        )
        .await
        .expect("added");

    assert_eq!(entry.subuser.permissions(), &ServerPermissionSet::all());
}

#[tokio::test]
async fn removal_revokes_sftp_sessions() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let owner_actor = Actor::regular(owner.id());
    fixture
        .service
        .add(&owner_actor, server.id(), member.email().as_str(), &[])
        .await
        .expect("added");

    fixture
        .service
        .remove(&owner_actor, server.id(), member.id())
        .await
        .expect("removed");

    assert_eq!(
        fixture.revoker.revocations(),
        vec![(server.id(), member.id())]
    );
    assert_eq!(
        fixture
            .service
            .list(&owner_actor, server.id())
            .await
            .expect("listed")
            .len(),
        0
    );
}

#[tokio::test]
async fn changing_permissions_is_logged_with_the_new_set() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let owner_actor = Actor::regular(owner.id());
    fixture
        .service
        .add(&owner_actor, server.id(), member.email().as_str(), &[])
        .await
        .expect("added");

    let entry = fixture
        .service
        .update(
            &owner_actor,
            server.id(),
            member.id(),
            &["control.restart".to_owned()],
        )
        .await
        .expect("updated");

    let events = fixture.events.events();
    let update = events
        .iter()
        .rev()
        .find(|event| event.event == "server:subuser.update")
        .expect("update logged");
    assert_eq!(update.permissions, entry.subuser.permissions().names());
    assert!(update.permissions.contains(&"control.restart".to_owned()));
    assert!(update.permissions.contains(&"websocket.connect".to_owned()));
    assert_eq!(
        fixture.revoker.revocations(),
        vec![(server.id(), member.id())]
    );
    let page = fixture
        .activity
        .query_activity(
            &ActivityQuery {
                event: Some(AuditEvent::ServerSubuserUpdate),
                ..ActivityQuery::default()
            },
            &ActivityScope::Global,
        )
        .await
        .expect("listed");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    let recorded = records[0]
        .properties()
        .get("permissions")
        .and_then(serde_json::Value::as_array)
        .expect("permissions recorded");
    let mut expected = entry.subuser.permissions().names();
    expected.sort();
    let mut actual: Vec<String> = recorded
        .iter()
        .map(|value| value.as_str().expect("permission name").to_owned())
        .collect();
    actual.sort();
    assert_eq!(actual, expected);
}

#[tokio::test]
async fn removing_a_subuser_logs_the_removed_permissions() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let owner_actor = Actor::regular(owner.id());
    fixture
        .service
        .add(
            &owner_actor,
            server.id(),
            member.email().as_str(),
            &["file.read".to_owned()],
        )
        .await
        .expect("added");

    fixture
        .service
        .remove(&owner_actor, server.id(), member.id())
        .await
        .expect("removed");

    let page = fixture
        .activity
        .query_activity(
            &ActivityQuery {
                event: Some(AuditEvent::ServerSubuserDelete),
                ..ActivityQuery::default()
            },
            &ActivityScope::Global,
        )
        .await
        .expect("listed");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    let removed = records[0]
        .properties()
        .get("permissions")
        .and_then(serde_json::Value::as_array)
        .expect("removed permissions recorded");
    assert!(removed.contains(&serde_json::json!("file.read")));
    assert!(removed.contains(&serde_json::json!("websocket.connect")));
}

#[tokio::test]
async fn subuser_without_control_start_is_refused_by_the_access_helper() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["control.stop".to_owned()],
        )
        .await
        .expect("added");

    let access = fixture
        .service
        .access_for(&Actor::regular(member.id()), &server)
        .await
        .expect("visible");
    assert_eq!(
        access.require(ServerPermission::ControlStart),
        Err(DomainError::Forbidden)
    );
    assert_eq!(access.require(ServerPermission::ControlStop), Ok(()));
}

#[tokio::test]
async fn subuser_with_control_restart_is_allowed() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["control.restart".to_owned()],
        )
        .await
        .expect("added");

    let access = fixture
        .service
        .access_for(&Actor::regular(member.id()), &server)
        .await
        .expect("visible");

    assert_eq!(access.require(ServerPermission::ControlRestart), Ok(()));
}

#[tokio::test]
async fn admin_with_subuser_create_can_add_a_subuser_to_any_server() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let admin = actor_with(&[Permission::SubuserCreate], None);
    let all: Vec<String> = ServerPermission::ALL
        .iter()
        .map(|permission| permission.as_str().to_owned())
        .collect();
    let entry = fixture
        .service
        .add(&admin, server.id(), member.email().as_str(), &all)
        .await
        .expect("admin adds");

    assert_eq!(entry.subuser.permissions(), &ServerPermissionSet::all());
}

#[tokio::test]
async fn admin_with_only_server_view_is_refused_subuser_management() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let viewer = actor_with(&[Permission::ServerView], None);
    let error = fixture
        .service
        .list(&viewer, server.id())
        .await
        .expect_err("viewing a server is not listing subusers");
    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn a_restricted_admin_cannot_manage_subusers_on_another_node() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    fixture.users.create(&owner).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let restricted = actor_with(
        &[Permission::SubuserList],
        Some(BTreeSet::from([NodeId::new()])),
    );
    let error = fixture
        .service
        .list(&restricted, server.id())
        .await
        .expect_err("outside the node scope");
    assert_eq!(error, DomainError::not_found("server"));
}

#[tokio::test]
async fn permission_catalog_is_grouped_by_area() {
    let catalog = SubuserService::catalog();

    let listed: Vec<ServerPermission> = catalog
        .iter()
        .flat_map(|(_, permissions)| permissions.iter().copied())
        .collect();

    assert_eq!(listed.len(), ServerPermission::ALL.len());
    assert!(
        catalog
            .iter()
            .all(|(_, permissions)| !permissions.is_empty())
    );
}

#[tokio::test]
async fn client_feature_flags_gate_optional_features() {
    let defaults = ClientFeatures::default();
    assert!(defaults.require_databases().is_ok());
    assert_eq!(defaults.require_allocations(), Err(DomainError::Forbidden));

    let disabled = ClientFeatures::new(false, false);
    assert_eq!(disabled.require_databases(), Err(DomainError::Forbidden));
}

#[tokio::test]
async fn subuser_permissions_helper_reads_the_assignment() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["file.read".to_owned()],
        )
        .await
        .expect("added");

    let permissions = fixture
        .service
        .subuser_permissions(server.id(), member.id())
        .await
        .expect("lookup")
        .expect("present");

    assert!(permissions.contains(ServerPermission::FileRead));
    assert!(
        fixture
            .subusers
            .find_by_server_and_user(server.id(), member.id())
            .await
            .expect("lookup")
            .is_some()
    );
}

#[tokio::test]
async fn adding_and_removing_a_subuser_notifies_the_user() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            member.email().as_str(),
            &["file.read".to_owned()],
        )
        .await
        .expect("added");
    let events = fixture.notifier.delivered_to(member.id());
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::SubuserAdded {
                server_id,
                server_name,
            } if *server_id == server.id() && server_name == "game"
        )),
        "the subuser receives a notification naming the server: {events:?}"
    );

    fixture
        .service
        .remove(&Actor::regular(owner.id()), server.id(), member.id())
        .await
        .expect("removed");
    let events = fixture.notifier.delivered_to(member.id());
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::SubuserRemoved {
                server_id,
                server_name,
            } if *server_id == server.id() && server_name == "game"
        )),
        "the removed subuser receives a notification naming the server: {events:?}"
    );
}

#[tokio::test]
async fn adding_an_unknown_email_creates_the_account_with_a_notification() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    fixture.users.create(&owner).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    let entry = fixture
        .service
        .add(
            &Actor::regular(owner.id()),
            server.id(),
            "new@example.com",
            &["file.read".to_owned()],
        )
        .await
        .expect("added");
    let events = fixture.notifier.delivered_to(entry.subuser.user_id());
    assert!(
        events
            .iter()
            .any(|event| matches!(event, NotificationEvent::AccountCreated)),
        "the created account receives its creation notification: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, NotificationEvent::SubuserAdded { .. })),
        "the new account also receives the server assignment notification"
    );
}

#[tokio::test]
async fn read_only_actor_cannot_manage_subusers_but_reads_the_server() {
    let fixture = subuser_fixture();
    let owner = user("owner@example.com");
    let member = user("member@example.com");
    fixture.users.create(&owner).await.expect("stored");
    fixture.users.create(&member).await.expect("stored");
    let server = server(owner.id(), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let read_only = Actor::regular(owner.id()).with_read_only(true);

    let error = fixture
        .service
        .add(
            &read_only,
            server.id(),
            member.email().as_str(),
            &["file.read".to_owned()],
        )
        .await
        .expect_err("a read-only actor cannot add a subuser");
    assert!(matches!(error, DomainError::Forbidden), "{error}");

    let access = fixture
        .service
        .access_for(&read_only, &server)
        .await
        .expect("the server stays visible");
    assert!(access.allows(ServerPermission::FileRead));
    assert!(!access.allows(ServerPermission::FileCreate));
}
