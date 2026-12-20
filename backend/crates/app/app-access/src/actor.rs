//! The resolved actor a subuser service checks: who is acting, what their
//! administrative permissions allow, and which nodes their roles restrict them
//! to.

use std::collections::BTreeSet;

use domain_access::{Permission, PermissionSet, Role};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, OrganizationId, RoleId, UserId};

/// An authenticated account with its administrative permissions and node
/// restriction resolved.
///
/// The HTTP layer derives it from the verified session or token; nothing in a
/// service trusts a client-supplied permission or identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    user_id: UserId,
    permissions: PermissionSet,
    allowed_nodes: Option<BTreeSet<NodeId>>,
    organizations: BTreeSet<OrganizationId>,
    read_only: bool,
    access_token: Option<ApiKeyId>,
}

impl Actor {
    /// Build an actor from resolved permissions and an optional node scope.
    #[must_use]
    pub fn new(
        user_id: UserId,
        permissions: PermissionSet,
        allowed_nodes: Option<BTreeSet<NodeId>>,
    ) -> Self {
        Self {
            user_id,
            permissions,
            allowed_nodes,
            organizations: BTreeSet::new(),
            read_only: false,
            access_token: None,
        }
    }

    /// An account with no roles and no permissions.
    #[must_use]
    pub fn regular(user_id: UserId) -> Self {
        Self {
            user_id,
            permissions: PermissionSet::empty(),
            allowed_nodes: None,
            organizations: BTreeSet::new(),
            read_only: false,
            access_token: None,
        }
    }

    /// The built-in Root Admin, who passes every check and ignores node
    /// restrictions.
    #[must_use]
    pub fn root_admin(user_id: UserId) -> Self {
        Self {
            user_id,
            permissions: PermissionSet::from_roles(&[Role::root_admin(RoleId::new())]),
            allowed_nodes: None,
            organizations: BTreeSet::new(),
            read_only: false,
            access_token: None,
        }
    }

    /// Restrict the actor to a set of nodes, as a role's node scope does.
    #[must_use]
    pub fn with_allowed_nodes(mut self, allowed_nodes: Option<BTreeSet<NodeId>>) -> Self {
        self.allowed_nodes = allowed_nodes;
        self
    }

    /// Record the organizations the account belongs to.
    #[must_use]
    pub fn with_organizations(mut self, organizations: BTreeSet<OrganizationId>) -> Self {
        self.organizations = organizations;
        self
    }

    /// The organizations the account belongs to.
    #[must_use]
    pub fn organizations(&self) -> &BTreeSet<OrganizationId> {
        &self.organizations
    }

    /// Restrict the actor to read-only server permissions, as demo mode does.
    #[must_use]
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Attach the API key the request came through, when any.
    #[must_use]
    pub fn with_access_token(mut self, access_token: Option<ApiKeyId>) -> Self {
        self.access_token = access_token;
        self
    }

    /// The API key the request came through, when any.
    #[must_use]
    pub fn access_token(&self) -> Option<ApiKeyId> {
        self.access_token
    }

    /// Whether the actor is restricted to read-only server permissions.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// The account id.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The administrative permissions the account holds.
    #[must_use]
    pub fn permissions(&self) -> &PermissionSet {
        &self.permissions
    }

    /// The node restriction, or `None` when the actor is unrestricted.
    #[must_use]
    pub fn allowed_nodes(&self) -> Option<&BTreeSet<NodeId>> {
        self.allowed_nodes.as_ref()
    }

    /// Whether the account is a Root Admin.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.permissions.is_root_admin()
    }

    /// Whether the account holds at least one administrative permission.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.permissions.is_admin()
    }

    /// Whether the actor holds `permission`.
    #[must_use]
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.allows(permission)
    }

    /// Require `permission`, refusing with [`DomainError::Forbidden`] when
    /// absent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission.
    pub fn require(&self, permission: Permission) -> Result<(), DomainError> {
        if self.allows(permission) {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// The audit context for actions this actor performs.
    #[must_use]
    pub fn audit_context(&self) -> domain_audit::AuditContext {
        let actor = match self.access_token {
            Some(token) => domain_audit::Actor::user_with_token(
                self.user_id,
                self.user_id.to_string(),
                None,
                token,
            ),
            None => domain_audit::Actor::user(
                self.user_id,
                self.user_id.to_string(),
                None,
                domain_audit::AuthMethod::Session,
            ),
        };
        domain_audit::AuditContext::from_actor(actor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_admin_passes_every_permission() {
        let actor = Actor::root_admin(UserId::new());

        for permission in Permission::ALL {
            assert!(
                actor.allows(*permission),
                "root admin must pass {permission}"
            );
        }
        assert!(actor.is_admin());
    }

    #[test]
    fn a_regular_account_holds_no_permission() {
        let actor = Actor::regular(UserId::new());

        assert!(!actor.is_admin());
        assert_eq!(
            actor.require(Permission::SubuserList),
            Err(DomainError::Forbidden)
        );
    }
}
