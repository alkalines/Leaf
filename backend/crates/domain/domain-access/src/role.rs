//! A role: a named set of permissions, optionally restricted to nodes.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId};
use serde::{Deserialize, Serialize};

use crate::permission::Permission;

/// Name of the built-in role that passes every permission check.
pub const ROOT_ADMIN_ROLE_NAME: &str = "Root Admin";

/// A set of permissions that can be assigned to users.
///
/// `node_ids` is `None` when the role is unrestricted; `Some` limits every
/// permission it grants to those nodes. The built-in Root Admin role cannot be
/// renamed or deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    id: RoleId,
    name: String,
    permissions: BTreeSet<Permission>,
    node_ids: Option<BTreeSet<NodeId>>,
    built_in: bool,
}

impl Role {
    /// Build a role, rejecting a blank name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: RoleId,
        name: impl Into<String>,
        permissions: BTreeSet<Permission>,
        node_ids: Option<BTreeSet<NodeId>>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        validate_name(&name)?;

        Ok(Self {
            id,
            name,
            permissions,
            node_ids,
            built_in: false,
        })
    }

    /// The built-in Root Admin role.
    #[must_use]
    pub fn root_admin(id: RoleId) -> Self {
        Self {
            id,
            name: ROOT_ADMIN_ROLE_NAME.to_owned(),
            permissions: BTreeSet::from([Permission::RootAdmin]),
            node_ids: None,
            built_in: true,
        }
    }

    /// The role identifier.
    #[must_use]
    pub fn id(&self) -> RoleId {
        self.id
    }

    /// The role name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The permissions this role grants.
    #[must_use]
    pub fn permissions(&self) -> &BTreeSet<Permission> {
        &self.permissions
    }

    /// The nodes this role is restricted to, or `None` when unrestricted.
    #[must_use]
    pub fn node_ids(&self) -> Option<&BTreeSet<NodeId>> {
        self.node_ids.as_ref()
    }

    /// Whether this is a built-in role.
    #[must_use]
    pub fn is_built_in(&self) -> bool {
        self.built_in
    }

    /// Whether this is the Root Admin role.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.built_in && self.name == ROOT_ADMIN_ROLE_NAME
    }

    /// Rename the role.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a built-in role and
    /// [`DomainError::Validation`] for a blank name.
    pub fn rename(&mut self, name: impl Into<String>) -> Result<(), DomainError> {
        if self.built_in {
            return Err(DomainError::Forbidden);
        }

        let name = name.into();
        validate_name(&name)?;
        self.name = name;
        Ok(())
    }

    /// Replace the granted permissions.
    pub fn set_permissions(&mut self, permissions: BTreeSet<Permission>) {
        self.permissions = permissions;
    }

    /// Replace the node restriction.
    pub fn set_node_ids(&mut self, node_ids: Option<BTreeSet<NodeId>>) {
        self.node_ids = node_ids;
    }

    /// Whether the role grants `permission`.
    #[must_use]
    pub fn grants(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

fn validate_name(name: &str) -> Result<(), DomainError> {
    if name.trim().is_empty() {
        return Err(DomainError::validation("name", "blank"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_name_is_rejected() {
        let error = Role::new(RoleId::new(), " ", BTreeSet::new(), None)
            .expect_err("blank names are invalid");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn the_root_admin_role_cannot_be_renamed() {
        let mut role = Role::root_admin(RoleId::new());
        assert!(matches!(role.rename("Other"), Err(DomainError::Forbidden)));
        assert_eq!(role.name(), ROOT_ADMIN_ROLE_NAME);
    }

    #[test]
    fn a_role_grants_its_permissions() {
        let role = Role::new(
            RoleId::new(),
            "Node reader",
            BTreeSet::from([Permission::NodeList, Permission::NodeView]),
            None,
        )
        .expect("valid role");

        assert!(role.grants(Permission::NodeList));
        assert!(!role.grants(Permission::NodeDelete));
    }
}
