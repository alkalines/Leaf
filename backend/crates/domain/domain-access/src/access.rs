//! The single helper every server-scoped handler and WebSocket upgrade uses to
//! decide whether an actor may act on a server.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, OrganizationId, UserId};

use crate::permission::Permission;
use crate::server_permission::{ServerPermission, ServerPermissionSet};
use crate::set::PermissionSet;

/// The resolved answer to "may this actor act on this server?".
///
/// The caller loads the server and, when the actor is a subuser of it, the
/// subuser's permission set. Every check below then follows the same rules:
/// Root Admin passes everything, the owner and an administrator holding
/// `server update` hold every server permission, and a subuser holds only
/// their explicit set. A stranger, or a node-restricted actor outside their
/// node scope, sees the server as absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAccess {
    actor_id: UserId,
    permissions: PermissionSet,
    allowed_nodes: Option<BTreeSet<NodeId>>,
    owner_id: Option<UserId>,
    owner_organization: Option<OrganizationId>,
    actor_organizations: BTreeSet<OrganizationId>,
    node_id: NodeId,
    subuser_permissions: Option<ServerPermissionSet>,
    read_only: bool,
}

impl ServerAccess {
    /// Assemble the helper from the actor, the server's ownership and node, and
    /// the actor's subuser grant when one exists.
    ///
    /// `allowed_nodes` is the node restriction of the actor's roles, or `None`
    /// when the actor is unrestricted.
    #[must_use]
    pub fn new(
        actor_id: UserId,
        permissions: PermissionSet,
        allowed_nodes: Option<BTreeSet<NodeId>>,
        owner_id: Option<UserId>,
        node_id: NodeId,
        subuser_permissions: Option<ServerPermissionSet>,
    ) -> Self {
        Self {
            actor_id,
            permissions,
            allowed_nodes,
            owner_id,
            owner_organization: None,
            actor_organizations: BTreeSet::new(),
            node_id,
            subuser_permissions,
            read_only: false,
        }
    }

    /// Recognize an organization owner and the organizations the actor belongs to.
    #[must_use]
    pub fn with_organization_owner(
        mut self,
        owner_organization: Option<OrganizationId>,
        actor_organizations: BTreeSet<OrganizationId>,
    ) -> Self {
        self.owner_organization = owner_organization;
        self.actor_organizations = actor_organizations;
        self
    }

    /// Restrict the actor to read-only server permissions, as demo mode does.
    #[must_use]
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    fn is_owner(&self) -> bool {
        self.owner_id == Some(self.actor_id)
            || self
                .owner_organization
                .is_some_and(|organization| self.actor_organizations.contains(&organization))
    }
    /// Whether the actor is a Root Admin.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.permissions.is_root_admin()
    }

    /// Whether the actor holds an administrative permission.
    #[must_use]
    pub fn admin_allows(&self, permission: Permission) -> bool {
        self.permissions.allows(permission)
    }

    fn node_allowed(&self) -> bool {
        if self.is_root_admin() {
            return true;
        }

        self.allowed_nodes
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&self.node_id))
    }

    fn has_subuser_admin_permission(&self) -> bool {
        [
            Permission::SubuserList,
            Permission::SubuserView,
            Permission::SubuserCreate,
            Permission::SubuserUpdate,
            Permission::SubuserDelete,
        ]
        .iter()
        .any(|permission| self.permissions.allows(*permission))
    }

    /// Whether the actor may see the server at all.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        if !self.node_allowed() {
            return false;
        }

        self.is_root_admin()
            || self.is_owner()
            || self.permissions.allows(Permission::ServerView)
            || self.permissions.allows(Permission::ServerUpdate)
            || self.subuser_permissions.is_some()
    }

    /// Whether the actor holds every server permission unconditionally.
    #[must_use]
    pub fn holds_all_permissions(&self) -> bool {
        !self.read_only
            && (self.is_root_admin()
                || self.is_owner()
                || self.permissions.allows(Permission::ServerUpdate))
    }

    /// Whether the actor may perform `permission` on the server.
    #[must_use]
    pub fn allows(&self, permission: ServerPermission) -> bool {
        if !self.is_visible() {
            return false;
        }

        if self.read_only {
            return permission.is_read_only();
        }

        if self.holds_all_permissions() {
            return true;
        }

        // An administrator with only "view server" may connect to the websocket,
        // because viewing the console is part of viewing the server.
        if permission == ServerPermission::WebsocketConnect
            && self.permissions.allows(Permission::ServerView)
        {
            return true;
        }

        self.subuser_permissions
            .as_ref()
            .is_some_and(|permissions| permissions.contains(permission))
    }

    /// Whether the actor may use the extension-registered permission `name`
    /// on the server.
    #[must_use]
    pub fn allows_extension(&self, name: &str) -> bool {
        if !self.is_visible() {
            return false;
        }

        if self.read_only {
            return false;
        }

        if self.holds_all_permissions() {
            return true;
        }

        self.subuser_permissions
            .as_ref()
            .is_some_and(|permissions| permissions.contains_extension(name))
    }

    /// Require `permission`, distinguishing an invisible server (`404`) from a
    /// visible one the actor lacks permission for (`403`).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an absent or invisible server and
    /// [`DomainError::Forbidden`] for a missing permission.
    pub fn require(&self, permission: ServerPermission) -> Result<(), DomainError> {
        if !self.is_visible() {
            return Err(DomainError::not_found("server"));
        }

        if self.allows(permission) {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// Require every permission in `permissions`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an absent or invisible server and
    /// [`DomainError::Forbidden`] for a missing permission.
    pub fn require_all(&self, permissions: &[ServerPermission]) -> Result<(), DomainError> {
        if !self.is_visible() {
            return Err(DomainError::not_found("server"));
        }

        if permissions
            .iter()
            .all(|permission| self.allows(*permission))
        {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// Require ownership or administration on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the actor is a subuser or a
    /// limited administrator.
    pub fn require_full_access(&self) -> Result<(), DomainError> {
        if self.holds_all_permissions() {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// Require the right to manage a server's subusers.
    ///
    /// An actor holding the administrative `admin_permission` may manage
    /// subusers on any server within their node scope. Otherwise the actor must
    /// be able to see the server and hold the matching server permission as
    /// owner, administrator, or subuser.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server is outside the actor's
    /// node scope or invisible, and [`DomainError::Forbidden`] when the actor
    /// sees the server but lacks both permissions.
    pub fn require_subuser_management(
        &self,
        admin_permission: Permission,
        server_permission: ServerPermission,
    ) -> Result<(), DomainError> {
        if !self.node_allowed() {
            return Err(DomainError::not_found("server"));
        }

        if self.read_only {
            return Err(DomainError::Forbidden);
        }

        if self.is_root_admin() || self.permissions.allows(admin_permission) {
            return Ok(());
        }

        if self.is_visible() && self.allows(server_permission) {
            return Ok(());
        }

        if self.is_visible() || self.has_subuser_admin_permission() {
            Err(DomainError::Forbidden)
        } else {
            Err(DomainError::not_found("server"))
        }
    }

    /// The permissions the actor effectively holds on this server, which is what
    /// subuser management clamps a new grant to.
    #[must_use]
    pub fn effective_permissions(&self) -> ServerPermissionSet {
        if !self.is_visible() {
            return ServerPermissionSet::websocket_only();
        }

        if self.read_only {
            return ServerPermissionSet::read_only();
        }

        if self.holds_all_permissions() {
            return ServerPermissionSet::all();
        }

        let mut set = self
            .subuser_permissions
            .clone()
            .unwrap_or_else(ServerPermissionSet::websocket_only);

        if self.permissions.allows(Permission::ServerView) {
            let mut permissions = set.iter().collect::<Vec<_>>();
            permissions.push(ServerPermission::WebsocketConnect);
            set = ServerPermissionSet::new(permissions);
        }

        set
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::role::Role;
    use leaf_kernel::id::RoleId;

    fn permissions(grants: &[Permission]) -> PermissionSet {
        let role = Role::new(
            RoleId::new(),
            "operator",
            grants.iter().copied().collect(),
            None,
        )
        .expect("valid role");

        PermissionSet::from_roles(&[role])
    }

    fn actor_with(
        grants: &[Permission],
        nodes: &[NodeId],
    ) -> (PermissionSet, Option<BTreeSet<NodeId>>) {
        let node_scope = if nodes.is_empty() {
            None
        } else {
            Some(nodes.iter().copied().collect())
        };

        (permissions(grants), node_scope)
    }

    fn subuser(grants: &[ServerPermission]) -> ServerPermissionSet {
        ServerPermissionSet::new(grants.iter().copied())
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
        assert_eq!(access.require(ServerPermission::SettingsReinstall), Ok(()));
    }

    #[test]
    fn organization_member_owns_an_organization_server() {
        let organization = OrganizationId::new();
        let actor = UserId::new();
        let organizations = BTreeSet::from([organization]);
        let access = ServerAccess::new(
            actor,
            PermissionSet::empty(),
            None,
            None,
            NodeId::new(),
            None,
        )
        .with_organization_owner(Some(organization), organizations);

        for permission in ServerPermission::ALL {
            assert!(
                access.allows(*permission),
                "organization member must hold {permission}"
            );
        }
    }

    #[test]
    fn root_admin_holds_every_server_permission() {
        let access = ServerAccess::new(
            UserId::new(),
            PermissionSet::from_roles(&[Role::root_admin(RoleId::new())]),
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
    fn administrator_with_server_update_holds_every_permission() {
        let (permissions, scope) = actor_with(&[Permission::ServerUpdate], &[]);
        let access = ServerAccess::new(
            UserId::new(),
            permissions,
            scope,
            Some(UserId::new()),
            NodeId::new(),
            None,
        );

        assert!(access.allows(ServerPermission::FileDelete));
        assert!(access.allows(ServerPermission::ControlStart));
    }

    #[test]
    fn subuser_without_control_start_is_refused() {
        let actor = UserId::new();
        let access = ServerAccess::new(
            actor,
            PermissionSet::empty(),
            None,
            Some(UserId::new()),
            NodeId::new(),
            Some(subuser(&[ServerPermission::ControlStop])),
        );

        let error = access
            .require(ServerPermission::ControlStart)
            .expect_err("no control start");

        assert_eq!(error, DomainError::Forbidden);
    }

    #[test]
    fn subuser_with_control_restart_is_allowed() {
        let access = ServerAccess::new(
            UserId::new(),
            PermissionSet::empty(),
            None,
            Some(UserId::new()),
            NodeId::new(),
            Some(subuser(&[ServerPermission::ControlRestart])),
        );

        assert_eq!(access.require(ServerPermission::ControlRestart), Ok(()));
    }

    #[test]
    fn stranger_sees_the_server_as_absent() {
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
    fn subuser_requires_both_websocket_connect_and_console_control() {
        let access = ServerAccess::new(
            UserId::new(),
            PermissionSet::empty(),
            None,
            Some(UserId::new()),
            NodeId::new(),
            Some(subuser(&[ServerPermission::WebsocketConnect])),
        );

        assert_eq!(
            access.require_all(&[
                ServerPermission::WebsocketConnect,
                ServerPermission::ControlConsole
            ]),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn administrator_with_only_view_server_connects_to_the_websocket() {
        let (permissions, scope) = actor_with(&[Permission::ServerView], &[]);
        let access = ServerAccess::new(
            UserId::new(),
            permissions,
            scope,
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
    fn node_restricted_actor_cannot_target_a_server_outside_their_nodes() {
        let allowed = NodeId::new();
        let other = NodeId::new();
        let (permissions, scope) = actor_with(
            &[Permission::ServerUpdate, Permission::NodeUpdate],
            &[allowed],
        );
        let access = ServerAccess::new(
            UserId::new(),
            permissions,
            scope,
            Some(UserId::new()),
            other,
            None,
        );

        assert!(!access.is_visible());
        assert_eq!(
            access.require(ServerPermission::ControlStart),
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
            Some(subuser(&[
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
    fn read_only_owner_keeps_only_read_permissions() {
        let owner = UserId::new();
        let access = ServerAccess::new(
            owner,
            PermissionSet::empty(),
            None,
            Some(owner),
            NodeId::new(),
            None,
        )
        .with_read_only(true);

        assert!(access.is_visible());
        assert!(!access.holds_all_permissions());
        assert!(access.allows(ServerPermission::FileRead));
        assert!(access.allows(ServerPermission::BackupDownload));
        assert!(!access.allows(ServerPermission::FileCreate));
        assert!(!access.allows(ServerPermission::ControlStart));
        assert!(!access.allows(ServerPermission::BackupRestore));
        assert_eq!(access.require(ServerPermission::FileRead), Ok(()));
        assert_eq!(
            access.require(ServerPermission::ControlStart),
            Err(DomainError::Forbidden)
        );
        assert_eq!(
            access.effective_permissions(),
            ServerPermissionSet::read_only()
        );
        assert_eq!(
            access.require_subuser_management(
                Permission::SubuserCreate,
                ServerPermission::UserCreate
            ),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn read_only_root_admin_cannot_mutate_servers() {
        let access = ServerAccess::new(
            UserId::new(),
            PermissionSet::from_roles(&[Role::root_admin(RoleId::new())]),
            None,
            Some(UserId::new()),
            NodeId::new(),
            None,
        )
        .with_read_only(true);

        assert!(!access.holds_all_permissions());
        assert!(access.allows(ServerPermission::StartupRead));
        assert!(!access.allows(ServerPermission::StartupUpdate));
        assert_eq!(
            access.effective_permissions(),
            ServerPermissionSet::read_only()
        );
    }
}
