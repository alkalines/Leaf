//! The resolved actor: who is acting and what their roles allow.

use std::collections::BTreeSet;

use leaf_kernel::id::{NodeId, UserId};

use crate::permission::AdminPermission;
use crate::role::Role;

/// An authenticated user with their administrative permissions resolved.
///
/// The HTTP layer builds it from the verified session and the role
/// assignments; nothing in a service trusts a client-supplied permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    user_id: UserId,
    root_admin: bool,
    permissions: BTreeSet<AdminPermission>,
    node_scope: Option<BTreeSet<NodeId>>,
}

impl Actor {
    /// The built-in Root Admin, who passes every check and ignores node
    /// restrictions.
    #[must_use]
    pub fn root_admin(user_id: UserId) -> Self {
        Self {
            user_id,
            root_admin: true,
            permissions: AdminPermission::ALL.iter().copied().collect(),
            node_scope: None,
        }
    }

    /// A user with no roles and no permissions.
    #[must_use]
    pub fn regular(user_id: UserId) -> Self {
        Self {
            user_id,
            root_admin: false,
            permissions: BTreeSet::new(),
            node_scope: None,
        }
    }

    /// Resolve an actor from the roles a user holds.
    ///
    /// `legacy_root_admin` carries the installation's first-account flag,
    /// which designates the seeded Root Admin until the role row is assigned.
    /// A user holding only node-restricted roles is limited to the union of
    /// their role node sets; an unrestricted role lifts the restriction. The
    /// Root Admin ignores every restriction.
    #[must_use]
    pub fn from_roles(user_id: UserId, roles: &[Role], legacy_root_admin: bool) -> Self {
        if legacy_root_admin || roles.iter().any(Role::is_root_admin) {
            return Self::root_admin(user_id);
        }

        let mut permissions = BTreeSet::new();
        for role in roles {
            permissions.extend(role.permissions().iter().copied());
        }

        let node_scope = if roles.is_empty() {
            None
        } else if roles.iter().all(Role::restricted_to_nodes) {
            let mut scope = BTreeSet::new();
            for role in roles {
                scope.extend(role.node_ids().iter().copied());
            }
            Some(scope)
        } else {
            None
        };

        Self {
            user_id,
            root_admin: false,
            permissions,
            node_scope,
        }
    }

    /// The account id.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// Whether the actor is the Root Admin.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.root_admin
    }

    /// Whether the actor is an administrator: Root Admin or holding at least
    /// one role permission.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.root_admin || !self.permissions.is_empty()
    }

    /// Whether the actor holds the permission. Root Admin passes everything.
    #[must_use]
    pub fn can(&self, permission: AdminPermission) -> bool {
        self.root_admin || self.permissions.contains(&permission)
    }

    /// The union of the permissions the actor's roles grant.
    #[must_use]
    pub fn permissions(&self) -> &BTreeSet<AdminPermission> {
        &self.permissions
    }

    /// Whether the actor is limited to a set of nodes.
    #[must_use]
    pub fn is_node_restricted(&self) -> bool {
        !self.root_admin && self.node_scope.is_some()
    }

    /// The node ids the actor may access, or `None` when unrestricted.
    #[must_use]
    pub fn node_scope(&self) -> Option<&BTreeSet<NodeId>> {
        self.node_scope.as_ref()
    }

    /// Whether the actor may see and act on a node.
    #[must_use]
    pub fn may_access_node(&self, node: NodeId) -> bool {
        if self.root_admin {
            return true;
        }

        match &self.node_scope {
            None => true,
            Some(scope) => scope.contains(&node),
        }
    }

    /// Whether the actor may use the application API with a panel session.
    ///
    /// A user limited to specific nodes cannot call it; Root Admin ignores the
    /// restriction and unrestricted accounts are unaffected.
    #[must_use]
    pub fn application_api_allowed(&self) -> bool {
        self.root_admin || self.node_scope.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role::RoleId;

    fn role(name: &str, permissions: &[AdminPermission], nodes: &[NodeId]) -> Role {
        Role::new(
            RoleId::new(),
            name,
            permissions.iter().copied().collect(),
            nodes.iter().copied().collect(),
        )
        .expect("valid role")
    }

    #[test]
    fn a_user_holds_the_union_of_their_roles_permissions() {
        let user = UserId::new();
        let roles = [
            role(
                "viewer",
                &[AdminPermission::ViewNode, AdminPermission::ListNode],
                &[],
            ),
            role("operator", &[AdminPermission::UpdateNode], &[]),
        ];

        let actor = Actor::from_roles(user, &roles, false);

        assert!(actor.can(AdminPermission::ViewNode));
        assert!(actor.can(AdminPermission::ListNode));
        assert!(actor.can(AdminPermission::UpdateNode));
        assert!(!actor.can(AdminPermission::DeleteNode));
        assert!(actor.is_admin());
    }

    #[test]
    fn a_user_without_roles_is_not_an_administrator() {
        let actor = Actor::from_roles(UserId::new(), &[], false);

        assert!(!actor.is_admin());
        assert!(!actor.can(AdminPermission::ViewNode));
        assert!(!actor.is_node_restricted());
    }

    #[test]
    fn root_admin_passes_every_permission() {
        let actor = Actor::root_admin(UserId::new());

        for permission in AdminPermission::ALL {
            assert!(actor.can(*permission), "root admin must pass {permission}");
        }
        assert!(actor.is_admin());
    }

    #[test]
    fn legacy_root_admin_flag_resolves_to_root_admin() {
        let actor = Actor::from_roles(UserId::new(), &[], true);

        assert!(actor.is_root_admin());
        assert!(actor.can(AdminPermission::DeleteRole));
    }

    #[test]
    fn node_restricted_roles_limit_the_actor_to_their_nodes() {
        let allowed = NodeId::new();
        let other = NodeId::new();
        let roles = [role(
            "node-a",
            &[AdminPermission::ViewNode, AdminPermission::UpdateNode],
            &[allowed],
        )];

        let actor = Actor::from_roles(UserId::new(), &roles, false);

        assert!(actor.is_node_restricted());
        assert!(actor.may_access_node(allowed));
        assert!(!actor.may_access_node(other));
        assert!(!actor.application_api_allowed());
    }

    #[test]
    fn an_unrestricted_role_lifts_the_node_restriction() {
        let restricted_node = NodeId::new();
        let roles = [
            role(
                "restricted",
                &[AdminPermission::ViewNode],
                &[restricted_node],
            ),
            role("global", &[AdminPermission::ViewNode], &[]),
        ];

        let actor = Actor::from_roles(UserId::new(), &roles, false);

        assert!(!actor.is_node_restricted());
        assert!(actor.may_access_node(NodeId::new()));
        assert!(actor.application_api_allowed());
    }

    #[test]
    fn root_admin_ignores_a_node_restriction() {
        let restricted = role("restricted", &[AdminPermission::ViewNode], &[NodeId::new()]);
        let mut root = Role::root_admin(RoleId::new());
        root.set_node_restrictions([NodeId::new()].into_iter().collect());

        let actor = Actor::from_roles(UserId::new(), &[restricted, root], false);

        assert!(actor.is_root_admin());
        assert!(!actor.is_node_restricted());
        assert!(actor.may_access_node(NodeId::new()));
    }

    #[test]
    fn a_role_whose_nodes_were_all_removed_grants_no_node_access() {
        let mut restricted = role("restricted", &[AdminPermission::ViewNode], &[NodeId::new()]);
        let removed = *restricted.node_ids().iter().next().expect("one node");
        restricted.remove_node(removed);

        let actor = Actor::from_roles(UserId::new(), &[restricted], false);

        assert!(actor.is_node_restricted());
        assert!(actor.node_scope().is_some_and(BTreeSet::is_empty));
        assert!(!actor.may_access_node(NodeId::new()));
        assert!(!actor.may_access_node(removed));
    }
}
