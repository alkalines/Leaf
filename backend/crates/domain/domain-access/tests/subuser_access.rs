//! Subuser domain behavior: server permissions, the server access helper, and
//! the subuser repository contract over the in-memory fake.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_access::fakes::InMemorySubuserRepository;
use domain_access::repository::{SubuserSeed, run_subuser_contract};
use domain_access::{
    Permission, PermissionSet, Role, ServerAccess, ServerPermission, ServerPermissionArea,
    ServerPermissionSet, Subuser, SubuserId, SubuserRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};

fn permission_set(
    permissions: &[Permission],
    allowed_nodes: Option<BTreeSet<NodeId>>,
) -> PermissionSet {
    let role = Role::new(
        RoleId::new(),
        "test-role",
        permissions.iter().copied().collect(),
        allowed_nodes,
    )
    .expect("valid role");

    PermissionSet::from_roles(&[role])
}

fn root_admin() -> PermissionSet {
    PermissionSet::from_roles(&[Role::root_admin(RoleId::new())])
}

fn subuser_permissions(permissions: &[ServerPermission]) -> ServerPermissionSet {
    ServerPermissionSet::new(permissions.iter().copied())
}

#[test]
fn the_server_catalog_groups_every_permission_by_area() {
    let catalog = ServerPermission::catalog();

    let listed: Vec<ServerPermission> = catalog
        .iter()
        .flat_map(|(_, permissions)| permissions.iter().copied())
        .collect();

    assert_eq!(listed.len(), ServerPermission::ALL.len());
    for permission in ServerPermission::ALL {
        assert!(listed.contains(permission), "missing {permission}");
    }
    for (area, permissions) in &catalog {
        assert!(
            permissions
                .iter()
                .all(|permission| permission.area() == *area),
            "group {area:?} contains a foreign permission"
        );
    }
    assert_eq!(ServerPermissionArea::ALL.len(), catalog.len());
}

#[test]
fn server_permission_sets_always_include_websocket_connect() {
    let set = ServerPermissionSet::new(std::iter::empty());

    assert!(set.contains(ServerPermission::WebsocketConnect));
    assert!(set.is_websocket_only());
}

#[test]
fn server_permission_sets_discard_unknown_names() {
    let set = ServerPermissionSet::from_names(["file.read", "nope.nope"]);
    let mut names = set.names();
    names.sort();

    assert_eq!(names, ["file.read", "websocket.connect"]);
    assert_eq!(set.names().len(), 2, "unknown name was discarded");
}

#[test]
fn subuser_ids_round_trip_through_text() {
    let id = SubuserId::new();

    assert_eq!(id.to_string().parse::<SubuserId>().expect("valid"), id);
    assert!("not-a-uuid".parse::<SubuserId>().is_err());
}

#[test]
fn a_subuser_always_keeps_websocket_connect() {
    let subuser = Subuser::new(
        SubuserId::new(),
        ServerId::new(),
        UserId::new(),
        ServerPermissionSet::from_names(["file.read"]),
    );

    assert!(subuser.permissions().contains(ServerPermission::FileRead));
    assert!(
        subuser
            .permissions()
            .contains(ServerPermission::WebsocketConnect)
    );
}

#[test]
fn owner_holds_every_server_permission() {
    let owner = UserId::new();
    let access = ServerAccess::new(
        owner,
        PermissionSet::empty(),
        None,
        Some(owner),
        NodeId::new(),
        None,
    );

    for permission in ServerPermission::ALL {
        assert!(access.allows(*permission), "owner must hold {permission}");
    }
}

#[test]
fn root_admin_holds_every_server_permission() {
    let access = ServerAccess::new(
        UserId::new(),
        root_admin(),
        None,
        Some(UserId::new()),
        NodeId::new(),
        None,
    );

    for permission in ServerPermission::ALL {
        assert!(access.allows(*permission));
    }
}

#[test]
fn an_administrator_with_server_update_holds_every_permission() {
    let access = ServerAccess::new(
        UserId::new(),
        permission_set(&[Permission::ServerUpdate], None),
        None,
        Some(UserId::new()),
        NodeId::new(),
        None,
    );

    assert!(access.allows(ServerPermission::FileDelete));
    assert!(access.allows(ServerPermission::ControlStart));
}

#[test]
fn a_subuser_holds_only_their_explicit_permissions() {
    let access = ServerAccess::new(
        UserId::new(),
        PermissionSet::empty(),
        None,
        Some(UserId::new()),
        NodeId::new(),
        Some(subuser_permissions(&[ServerPermission::ControlRestart])),
    );

    assert_eq!(access.require(ServerPermission::ControlRestart), Ok(()));
    assert_eq!(
        access.require(ServerPermission::ControlStart),
        Err(DomainError::Forbidden)
    );
}

#[test]
fn a_stranger_sees_the_server_as_absent() {
    let access = ServerAccess::new(
        UserId::new(),
        PermissionSet::empty(),
        None,
        Some(UserId::new()),
        NodeId::new(),
        None,
    );

    assert!(!access.is_visible());
    assert_eq!(
        access.require(ServerPermission::ControlStart),
        Err(DomainError::not_found("server"))
    );
}

#[test]
fn an_administrator_with_only_server_view_connects_to_the_websocket() {
    let access = ServerAccess::new(
        UserId::new(),
        permission_set(&[Permission::ServerView], None),
        None,
        Some(UserId::new()),
        NodeId::new(),
        None,
    );

    assert_eq!(access.require(ServerPermission::WebsocketConnect), Ok(()));
    assert_eq!(
        access.require(ServerPermission::ControlStart),
        Err(DomainError::Forbidden)
    );
}

#[test]
fn a_node_restricted_actor_cannot_target_a_server_outside_their_nodes() {
    let allowed = NodeId::new();
    let other = NodeId::new();
    let access = ServerAccess::new(
        UserId::new(),
        permission_set(
            &[Permission::ServerUpdate, Permission::SubuserList],
            Some(BTreeSet::from([allowed])),
        ),
        Some(BTreeSet::from([allowed])),
        Some(UserId::new()),
        other,
        None,
    );

    assert!(!access.is_visible());
    assert_eq!(
        access.require(ServerPermission::ControlStart),
        Err(DomainError::not_found("server"))
    );
    assert_eq!(
        access.require_subuser_management(Permission::SubuserList, ServerPermission::UserRead),
        Err(DomainError::not_found("server"))
    );
}

#[test]
fn effective_permissions_clamp_to_what_the_actor_holds() {
    let manager = ServerAccess::new(
        UserId::new(),
        PermissionSet::empty(),
        None,
        Some(UserId::new()),
        NodeId::new(),
        Some(subuser_permissions(&[
            ServerPermission::UserCreate,
            ServerPermission::FileRead,
        ])),
    );
    let held = manager.effective_permissions();

    assert!(held.contains(ServerPermission::UserCreate));
    assert!(held.contains(ServerPermission::FileRead));
    assert!(!held.contains(ServerPermission::BackupCreate));

    let owner_id = UserId::new();
    let owner = ServerAccess::new(
        owner_id,
        PermissionSet::empty(),
        None,
        Some(owner_id),
        NodeId::new(),
        None,
    );
    assert_eq!(owner.effective_permissions(), ServerPermissionSet::all());
}

#[test]
fn subuser_management_allows_a_holder_of_the_admin_permission_without_server_view() {
    let access = ServerAccess::new(
        UserId::new(),
        permission_set(&[Permission::SubuserList], None),
        None,
        Some(UserId::new()),
        NodeId::new(),
        None,
    );

    assert_eq!(
        access.require_subuser_management(Permission::SubuserList, ServerPermission::UserRead),
        Ok(())
    );
    assert_eq!(
        access.require_subuser_management(Permission::SubuserCreate, ServerPermission::UserCreate),
        Err(DomainError::Forbidden)
    );
}

#[test]
fn an_owner_with_a_partial_admin_role_still_manages_subusers() {
    let owner = UserId::new();
    let access = ServerAccess::new(
        owner,
        permission_set(&[Permission::SubuserList], None),
        None,
        Some(owner),
        NodeId::new(),
        None,
    );

    assert_eq!(
        access.require_subuser_management(Permission::SubuserCreate, ServerPermission::UserCreate),
        Ok(())
    );
}

#[test]
fn subuser_management_requires_the_server_permission_from_a_subuser() {
    let access = ServerAccess::new(
        UserId::new(),
        PermissionSet::empty(),
        None,
        Some(UserId::new()),
        NodeId::new(),
        Some(subuser_permissions(&[ServerPermission::FileRead])),
    );

    assert_eq!(
        access.require_subuser_management(Permission::SubuserList, ServerPermission::UserRead),
        Err(DomainError::Forbidden)
    );
}

#[tokio::test]
async fn the_in_memory_subuser_repository_honours_the_contract() {
    run_subuser_contract(|| async {
        let repository: Arc<dyn SubuserRepository> = Arc::new(InMemorySubuserRepository::default());
        let seed = SubuserSeed {
            server: ServerId::new(),
            other_server: ServerId::new(),
            user: UserId::new(),
            other_user: UserId::new(),
        };
        (repository, seed)
    })
    .await;
}
#[test]
fn subuser_extension_permissions_follow_the_subuser_grant() {
    let owner = UserId::new();
    let subuser = UserId::new();
    let node = NodeId::new();
    let permissions = ServerPermissionSet::with_extensions(
        [ServerPermission::FileRead],
        ["audit.read".to_owned()],
    );
    let access = ServerAccess::new(
        subuser,
        PermissionSet::empty(),
        None,
        Some(owner),
        node,
        Some(permissions),
    );

    assert!(access.allows_extension("audit.read"));
    assert!(!access.allows_extension("audit.delete"));

    let owner_access =
        ServerAccess::new(owner, PermissionSet::empty(), None, Some(owner), node, None);
    assert!(owner_access.allows_extension("audit.read"));
}
