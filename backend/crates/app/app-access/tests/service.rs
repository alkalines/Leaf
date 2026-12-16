//! Access use cases over fakes: roles, Root Admin, node restriction, subusers.

use std::collections::BTreeSet;
use std::sync::Arc;

use app_access::{ClientFeatures, RoleChanges, RoleService, SubuserService};
use app_auth::PasswordHasher;
use domain_access::fakes::{
    InMemoryAccessEvents, InMemoryRoleRepository, InMemorySubuserRepository, RecordingSftpRevoker,
};
use domain_access::{
    Actor, AdminPermission, Role, RoleId, RoleRepository, ServerPermission, ServerPermissionSet,
    SubuserRepository,
};
use domain_nodes::{Node, NodeStatus};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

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

fn admin_actor() -> Actor {
    Actor::root_admin(UserId::new())
}

fn role_with(name: &str, permissions: &[AdminPermission], nodes: &[NodeId]) -> Role {
    Role::new(
        RoleId::new(),
        name,
        permissions.iter().copied().collect::<BTreeSet<_>>(),
        nodes.iter().copied().collect::<BTreeSet<_>>(),
    )
    .expect("valid role")
}

fn server(owner: UserId, node: NodeId) -> Server {
    Server::new(
        ServerId::new(),
        owner,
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

struct RoleFixture {
    service: RoleService,
    roles: Arc<InMemoryRoleRepository>,
    users: Arc<InMemoryUserRepository>,
}

fn role_fixture() -> RoleFixture {
    let roles = Arc::new(InMemoryRoleRepository::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let service = RoleService::new(roles.clone(), users.clone());

    RoleFixture {
        service,
        roles,
        users,
    }
}

struct SubuserFixture {
    service: SubuserService,
    subusers: Arc<InMemorySubuserRepository>,
    users: Arc<InMemoryUserRepository>,
    servers: Arc<InMemoryServerRepository>,
    revoker: Arc<RecordingSftpRevoker>,
    events: Arc<InMemoryAccessEvents>,
}

fn subuser_fixture() -> SubuserFixture {
    let subusers = Arc::new(InMemorySubuserRepository::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let revoker = Arc::new(RecordingSftpRevoker::default());
    let events = Arc::new(InMemoryAccessEvents::default());

    let service = SubuserService::new(
        subusers.clone(),
        users.clone(),
        servers.clone(),
        Arc::new(PlainHasher),
        revoker.clone(),
        events.clone(),
    );

    SubuserFixture {
        service,
        subusers,
        users,
        servers,
        revoker,
        events,
    }
}

#[tokio::test]
async fn root_admin_seed_is_created_once() {
    let fixture = role_fixture();

    let first = fixture.service.ensure_root_admin().await.expect("seeded");
    let second = fixture
        .service
        .ensure_root_admin()
        .await
        .expect("already seeded");

    assert_eq!(first, second);
    assert!(first.is_root_admin());
    assert_eq!(fixture.roles.list().await.expect("list").len(), 1);
}

#[tokio::test]
async fn permission_granted_through_role_allows_the_action() {
    let fixture = role_fixture();
    let actor_id = UserId::new();
    let role = role_with(
        "node-viewer",
        &[AdminPermission::ViewNode, AdminPermission::ListNode],
        &[],
    );
    fixture.roles.create(&role).await.expect("stored");
    fixture
        .roles
        .assign_roles(actor_id, &[role.id()])
        .await
        .expect("assigned");

    let account = User::new(
        actor_id,
        "viewer@example.com".parse::<Email>().expect("valid"),
        PasswordHash::from_encoded("plain:pw").expect("valid"),
        false,
    );
    let actor = fixture
        .service
        .resolve_actor(&account)
        .await
        .expect("resolves");

    assert_eq!(actor.user_id(), actor_id);
    assert!(actor.can(AdminPermission::ViewNode));
    assert!(actor.can(AdminPermission::ListNode));
    assert!(!actor.can(AdminPermission::DeleteNode));
}

#[tokio::test]
async fn permission_absent_refuses_the_action() {
    let fixture = role_fixture();
    let account = user("plain@example.com");
    fixture.users.create(&account).await.expect("stored");

    let actor = fixture
        .service
        .resolve_actor(&account)
        .await
        .expect("resolves");

    let error = fixture
        .service
        .list(&actor)
        .await
        .expect_err("no role permission");

    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn root_admin_bypasses_role_checks() {
    let fixture = role_fixture();
    let root = Actor::root_admin(UserId::new());

    for permission in AdminPermission::ALL {
        assert!(root.can(*permission));
    }
    assert_eq!(fixture.service.list(&root).await.expect("allowed").len(), 0);
}

#[tokio::test]
async fn root_admin_role_cannot_be_assigned_over_the_api() {
    let fixture = role_fixture();
    let root = fixture.service.ensure_root_admin().await.expect("seeded");
    let target = user("target@example.com");
    fixture.users.create(&target).await.expect("stored");

    let error = fixture
        .service
        .assign_roles(&admin_actor(), target.id(), &[root.id()])
        .await
        .expect_err("root admin is refused");

    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn last_root_admin_cannot_be_deleted() {
    let fixture = role_fixture();
    let root_role = fixture.service.ensure_root_admin().await.expect("seeded");
    let root_user = user("root@example.com");
    fixture.users.create(&root_user).await.expect("stored");
    fixture
        .roles
        .assign_roles(root_user.id(), &[root_role.id()])
        .await
        .expect("assigned");

    let error = fixture
        .service
        .guard_user_deletion(&admin_actor(), root_user.id())
        .await
        .expect_err("last root admin protected");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert!(
        fixture
            .users
            .find_by_id(root_user.id())
            .await
            .expect("lookup")
            .is_some()
    );
}

#[tokio::test]
async fn a_non_root_admin_cannot_delete_a_root_admin() {
    let fixture = role_fixture();
    let root_role = fixture.service.ensure_root_admin().await.expect("seeded");
    let first_root = user("first-root@example.com");
    let second_root = user("second-root@example.com");
    fixture.users.create(&first_root).await.expect("stored");
    fixture.users.create(&second_root).await.expect("stored");
    fixture
        .roles
        .assign_roles(first_root.id(), &[root_role.id()])
        .await
        .expect("assigned");
    fixture
        .roles
        .assign_roles(second_root.id(), &[root_role.id()])
        .await
        .expect("assigned");

    let manager_role = role_with("user-manager", &[AdminPermission::DeleteUser], &[]);
    fixture.roles.create(&manager_role).await.expect("stored");
    let manager_id = UserId::new();
    fixture
        .roles
        .assign_roles(manager_id, &[manager_role.id()])
        .await
        .expect("assigned");
    let manager = Actor::from_roles(manager_id, &[manager_role], false);

    let error = fixture
        .service
        .guard_user_deletion(&manager, second_root.id())
        .await
        .expect_err("non-root admin cannot delete a root admin");

    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn restricted_user_sees_only_their_nodes() {
    let allowed = NodeId::new();
    let other = NodeId::new();
    let role = role_with(
        "node-a",
        &[AdminPermission::ListNode, AdminPermission::ViewNode],
        &[allowed],
    );
    let actor = Actor::from_roles(UserId::new(), &[role], false);

    let node = |id: NodeId, name: &str| {
        Node::new(
            id,
            name.to_owned(),
            "10.0.0.5".to_owned(),
            7171,
            "rack-a".to_owned(),
            NodeStatus::Online,
        )
        .expect("valid node")
    };
    let nodes = vec![node(allowed, "node-a"), node(other, "node-b")];

    let visible = RoleService::visible_nodes(&actor, &nodes);

    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id(), allowed);
}

#[tokio::test]
async fn restricted_user_cannot_target_another_node() {
    let allowed = NodeId::new();
    let other = NodeId::new();
    let role = role_with("node-a", &[AdminPermission::UpdateNode], &[allowed]);
    let actor = Actor::from_roles(UserId::new(), &[role], false);

    assert_eq!(RoleService::require_node(&actor, allowed), Ok(()));
    assert_eq!(
        RoleService::require_node(&actor, other),
        Err(DomainError::not_found("node"))
    );
}

#[tokio::test]
async fn restriction_survives_node_removal() {
    let fixture = role_fixture();
    let node = NodeId::new();
    let role = role_with("node-a", &[AdminPermission::ViewNode], &[node]);
    fixture.roles.create(&role).await.expect("stored");

    fixture
        .service
        .forget_node(node)
        .await
        .expect("forgets the node");

    let stored = fixture
        .roles
        .find_by_id(role.id())
        .await
        .expect("lookup")
        .expect("present");

    assert!(stored.restricted_to_nodes());
    assert!(stored.node_ids().is_empty());

    let actor = Actor::from_roles(UserId::new(), &[stored], false);
    assert!(actor.is_node_restricted());
    assert!(!actor.may_access_node(node));
    assert!(!actor.may_access_node(NodeId::new()));
}

#[tokio::test]
async fn role_assigned_blocks_deletion() {
    let fixture = role_fixture();
    let role = role_with("viewer", &[AdminPermission::ViewNode], &[]);
    fixture.roles.create(&role).await.expect("stored");
    fixture
        .roles
        .assign_roles(UserId::new(), &[role.id()])
        .await
        .expect("assigned");

    let error = fixture
        .service
        .delete(&admin_actor(), role.id())
        .await
        .expect_err("role is in use");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert!(
        fixture
            .roles
            .find_by_id(role.id())
            .await
            .expect("lookup")
            .is_some()
    );
}

#[tokio::test]
async fn root_admin_role_is_protected_from_delete_and_rename() {
    let fixture = role_fixture();
    let root = fixture.service.ensure_root_admin().await.expect("seeded");

    let delete_error = fixture
        .service
        .delete(&admin_actor(), root.id())
        .await
        .expect_err("root admin protected");
    assert_eq!(delete_error, DomainError::Forbidden);

    let rename_error = fixture
        .service
        .update(
            &admin_actor(),
            root.id(),
            RoleChanges {
                name: Some("Renamed".to_owned()),
                ..RoleChanges::default()
            },
        )
        .await
        .expect_err("root admin protected");
    assert!(
        matches!(rename_error, DomainError::Validation { .. }),
        "{rename_error}"
    );

    let stored = fixture
        .roles
        .find_by_id(root.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(stored.is_root_admin());
}

#[tokio::test]
async fn roles_can_be_created_listed_viewed_updated_and_deleted() {
    let fixture = role_fixture();
    let admin = admin_actor();

    let created = fixture
        .service
        .create(
            &admin,
            "node-operator",
            [AdminPermission::ViewNode].into_iter().collect(),
            BTreeSet::new(),
        )
        .await
        .expect("created");

    assert_eq!(fixture.service.list(&admin).await.expect("listed").len(), 1);
    assert_eq!(
        fixture
            .service
            .get(&admin, created.id())
            .await
            .expect("viewed"),
        created
    );

    let updated = fixture
        .service
        .update(
            &admin,
            created.id(),
            RoleChanges {
                name: Some("node-admin".to_owned()),
                permissions: Some([AdminPermission::UpdateNode].into_iter().collect()),
                node_ids: None,
            },
        )
        .await
        .expect("updated");
    assert_eq!(updated.name(), "node-admin");
    assert!(updated.grants(AdminPermission::UpdateNode));

    fixture
        .service
        .delete(&admin, created.id())
        .await
        .expect("deleted");
    assert!(matches!(
        fixture.service.get(&admin, created.id()).await,
        Err(DomainError::NotFound { .. })
    ));
}

#[tokio::test]
async fn a_root_admin_cannot_hold_other_roles() {
    let fixture = role_fixture();
    let root = fixture.service.ensure_root_admin().await.expect("seeded");
    let viewer = role_with("viewer", &[AdminPermission::ViewNode], &[]);
    fixture.roles.create(&viewer).await.expect("stored");
    let root_user = user("root@example.com");
    fixture.users.create(&root_user).await.expect("stored");
    fixture
        .roles
        .assign_roles(root_user.id(), &[root.id()])
        .await
        .expect("assigned");

    let error = fixture
        .service
        .assign_roles(&admin_actor(), root_user.id(), &[viewer.id()])
        .await
        .expect_err("root admin holds no other roles");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_role_grants_administration() {
    let fixture = role_fixture();
    let target = user("promoted@example.com");
    fixture.users.create(&target).await.expect("stored");
    let role = role_with("node-viewer", &[AdminPermission::ViewNode], &[]);
    fixture.roles.create(&role).await.expect("stored");

    fixture
        .service
        .assign_roles(&admin_actor(), target.id(), &[role.id()])
        .await
        .expect("assigned");

    let stored = fixture
        .users
        .find_by_id(target.id())
        .await
        .expect("lookup")
        .expect("present");
    let actor = fixture
        .service
        .resolve_actor(&stored)
        .await
        .expect("resolves");
    assert!(actor.is_admin());
    assert!(actor.can(AdminPermission::ViewNode));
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
