//! The single helper every server-scoped handler and WebSocket upgrade uses to
//! decide whether an actor may act on a server.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

use crate::actor::Actor;
use crate::permission::{AdminPermission, ServerPermission, ServerPermissionSet};

/// The resolved answer to "may this actor act on this server?".
///
/// The caller loads the server and, when the actor is a subuser of it, the
/// subuser's permission set. Every check below then follows the same rules:
/// Root Admin passes everything, the owner and an administrator holding
/// `update server` hold every server permission, and a subuser holds only
/// their explicit set. A stranger, or a node-restricted actor outside their
/// node scope, sees the server as absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAccess {
    actor: Actor,
    owner_id: UserId,
    node_id: NodeId,
    subuser_permissions: Option<ServerPermissionSet>,
}

impl ServerAccess {
    /// Assemble the helper from the actor, the server's ownership and node, and
    /// the actor's subuser grant when one exists.
    #[must_use]
    pub fn new(
        actor: Actor,
        owner_id: UserId,
        node_id: NodeId,
        subuser_permissions: Option<ServerPermissionSet>,
    ) -> Self {
        Self {
            actor,
            owner_id,
            node_id,
            subuser_permissions,
        }
    }

    /// Whether the actor may see the server at all.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        if self.actor.is_node_restricted() && !self.actor.may_access_node(self.node_id) {
            return false;
        }

        self.actor.is_root_admin()
            || self.actor.user_id() == self.owner_id
            || self.actor.can(AdminPermission::ViewServer)
            || self.actor.can(AdminPermission::UpdateServer)
            || self.subuser_permissions.is_some()
    }

    /// Whether the actor holds every server permission unconditionally.
    #[must_use]
    pub fn holds_all_permissions(&self) -> bool {
        self.actor.is_root_admin()
            || self.actor.user_id() == self.owner_id
            || self.actor.can(AdminPermission::UpdateServer)
    }

    /// Whether the actor may perform `permission` on the server.
    #[must_use]
    pub fn allows(&self, permission: ServerPermission) -> bool {
        if !self.is_visible() {
            return false;
        }

        if self.holds_all_permissions() {
            return true;
        }

        // An administrator with only "view server" may connect to the websocket,
        // because viewing the console is part of viewing the server.
        if permission == ServerPermission::WebsocketConnect
            && self.actor.can(AdminPermission::ViewServer)
        {
            return true;
        }

        self.subuser_permissions
            .as_ref()
            .is_some_and(|permissions| permissions.contains(permission))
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

    /// The permissions the actor effectively holds on this server, which is what
    /// subuser management clamps a new grant to.
    #[must_use]
    pub fn effective_permissions(&self) -> ServerPermissionSet {
        if !self.is_visible() {
            return ServerPermissionSet::websocket_only();
        }

        if self.holds_all_permissions() {
            return ServerPermissionSet::all();
        }

        let mut set = self
            .subuser_permissions
            .clone()
            .unwrap_or_else(ServerPermissionSet::websocket_only);

        if self.actor.can(AdminPermission::ViewServer) {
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
    use crate::role::{Role, RoleId};

    fn actor_with(permissions: &[AdminPermission], nodes: &[NodeId]) -> Actor {
        let role = Role::new(
            RoleId::new(),
            "operator",
            permissions.iter().copied().collect::<BTreeSet<_>>(),
            nodes.iter().copied().collect::<BTreeSet<_>>(),
        )
        .expect("valid role");

        Actor::from_roles(UserId::new(), &[role], false)
    }

    fn subuser(permissions: &[ServerPermission]) -> ServerPermissionSet {
        ServerPermissionSet::new(permissions.iter().copied())
    }

    #[test]
    fn owner_holds_every_server_permission() {
        let owner = UserId::new();
        let access = ServerAccess::new(Actor::regular(owner), owner, NodeId::new(), None);

        for permission in ServerPermission::ALL {
            assert!(access.allows(*permission), "owner must hold {permission}");
        }
        assert_eq!(access.require(ServerPermission::SettingsReinstall), Ok(()));
    }

    #[test]
    fn root_admin_holds_every_server_permission() {
        let access = ServerAccess::new(
            Actor::root_admin(UserId::new()),
            UserId::new(),
            NodeId::new(),
            None,
        );

        for permission in ServerPermission::ALL {
            assert!(access.allows(*permission));
        }
    }

    #[test]
    fn administrator_with_server_update_holds_every_permission() {
        let access = ServerAccess::new(
            actor_with(&[AdminPermission::UpdateServer], &[]),
            UserId::new(),
            NodeId::new(),
            None,
        );

        assert!(access.allows(ServerPermission::FileDelete));
        assert!(access.allows(ServerPermission::ControlStart));
    }

    #[test]
    fn subuser_without_control_start_is_refused() {
        let actor = Actor::regular(UserId::new());
        let access = ServerAccess::new(
            actor,
            UserId::new(),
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
            Actor::regular(UserId::new()),
            UserId::new(),
            NodeId::new(),
            Some(subuser(&[ServerPermission::ControlRestart])),
        );

        assert_eq!(access.require(ServerPermission::ControlRestart), Ok(()));
    }

    #[test]
    fn stranger_sees_the_server_as_absent() {
        let access = ServerAccess::new(
            Actor::regular(UserId::new()),
            UserId::new(),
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
            Actor::regular(UserId::new()),
            UserId::new(),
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
        let access = ServerAccess::new(
            actor_with(&[AdminPermission::ViewServer], &[]),
            UserId::new(),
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
        let actor = actor_with(
            &[AdminPermission::UpdateServer, AdminPermission::UpdateNode],
            &[allowed],
        );
        let access = ServerAccess::new(actor, UserId::new(), other, None);

        assert!(!access.is_visible());
        assert_eq!(
            access.require(ServerPermission::ControlStart),
            Err(DomainError::not_found("server"))
        );
    }

    #[test]
    fn effective_permissions_clamp_to_what_the_actor_holds() {
        let manager = ServerAccess::new(
            Actor::regular(UserId::new()),
            UserId::new(),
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
        let owner = ServerAccess::new(Actor::regular(owner_id), owner_id, NodeId::new(), None);
        assert_eq!(owner.effective_permissions(), ServerPermissionSet::all());
    }
}
