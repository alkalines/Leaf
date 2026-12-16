//! An administrative role: a named permission set optionally limited to nodes.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::permission::AdminPermission;

/// The name of the built-in role that passes every permission check.
pub const ROOT_ADMIN_NAME: &str = "Root Admin";

/// Identifier of a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RoleId(Uuid);

impl RoleId {
    /// Generate a fresh, time-ordered identifier.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Wrap an existing UUID, which is how a database row becomes an id.
    #[must_use]
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Borrow the underlying UUID.
    #[must_use]
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for RoleId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for RoleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for RoleId {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| DomainError::validation("role_id", "not a UUID"))
    }
}

impl Serialize for RoleId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for RoleId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_str(&text).map_err(serde::de::Error::custom)
    }
}

/// A named set of administrative permissions, optionally limited to nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    id: RoleId,
    name: String,
    permissions: BTreeSet<AdminPermission>,
    restricted_to_nodes: bool,
    node_ids: BTreeSet<NodeId>,
}

impl Role {
    /// Build a role created through the application API.
    ///
    /// The name is trimmed and cannot be blank or the reserved Root Admin
    /// name. A non-empty node set makes the role node-restricted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank or reserved name.
    pub fn new(
        id: RoleId,
        name: impl Into<String>,
        permissions: BTreeSet<AdminPermission>,
        node_ids: BTreeSet<NodeId>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        let name = normalized_name(&name)?;

        if name == ROOT_ADMIN_NAME {
            return Err(DomainError::validation(
                "name",
                "reserved for the built-in root admin role",
            ));
        }

        let restricted_to_nodes = !node_ids.is_empty();

        Ok(Self {
            id,
            name,
            permissions,
            restricted_to_nodes,
            node_ids,
        })
    }

    /// Rebuild a role from stored parts, including the built-in Root Admin.
    ///
    /// # Errors
    /// Returns [`DomainError::Validation`] for a blank name.
    pub fn from_parts(
        id: RoleId,
        name: impl Into<String>,
        permissions: BTreeSet<AdminPermission>,
        restricted_to_nodes: bool,
        node_ids: BTreeSet<NodeId>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        let name = normalized_name(&name)?;

        Ok(Self {
            id,
            name,
            permissions,
            restricted_to_nodes: restricted_to_nodes && !node_ids.is_empty(),
            node_ids,
        })
    }

    /// The built-in Root Admin role: every permission, no node restriction.
    #[must_use]
    pub fn root_admin(id: RoleId) -> Self {
        Self {
            id,
            name: ROOT_ADMIN_NAME.to_owned(),
            permissions: AdminPermission::ALL.iter().copied().collect(),
            restricted_to_nodes: false,
            node_ids: BTreeSet::new(),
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

    /// Whether this is the built-in Root Admin role.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.name == ROOT_ADMIN_NAME
    }

    /// The permissions the role grants.
    #[must_use]
    pub fn permissions(&self) -> &BTreeSet<AdminPermission> {
        &self.permissions
    }

    /// Whether the role grants the permission. Root Admin grants everything.
    #[must_use]
    pub fn grants(&self, permission: AdminPermission) -> bool {
        self.is_root_admin() || self.permissions.contains(&permission)
    }

    /// Whether the role is limited to a set of nodes.
    #[must_use]
    pub fn restricted_to_nodes(&self) -> bool {
        self.restricted_to_nodes
    }

    /// The nodes the role is limited to.
    #[must_use]
    pub fn node_ids(&self) -> &BTreeSet<NodeId> {
        &self.node_ids
    }

    /// Rename the role.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for the Root Admin role and
    /// [`DomainError::Validation`] for a blank or reserved name.
    pub fn rename(&mut self, name: impl Into<String>) -> Result<(), DomainError> {
        if self.is_root_admin() {
            return Err(DomainError::Forbidden);
        }

        let name = name.into();
        let name = normalized_name(&name)?;

        if name == ROOT_ADMIN_NAME {
            return Err(DomainError::validation(
                "name",
                "reserved for the built-in root admin role",
            ));
        }

        self.name = name;
        Ok(())
    }

    /// Replace the permissions the role grants.
    pub fn set_permissions(&mut self, permissions: BTreeSet<AdminPermission>) {
        self.permissions = permissions;
    }

    /// Replace the node restriction.
    ///
    /// A non-empty set restricts the role to those nodes; an empty set lifts
    /// the restriction. Root Admin ignores node restrictions.
    pub fn set_node_restrictions(&mut self, node_ids: BTreeSet<NodeId>) {
        if self.is_root_admin() {
            return;
        }

        self.restricted_to_nodes = !node_ids.is_empty();
        self.node_ids = node_ids;
    }

    /// Drop one node from the restriction, keeping the role restricted even
    /// when the set becomes empty: a deleted node must not widen the role.
    pub fn remove_node(&mut self, node_id: NodeId) {
        self.node_ids.remove(&node_id);
    }
}

fn normalized_name(name: &str) -> Result<String, DomainError> {
    let trimmed = name.trim();

    if trimmed.is_empty() {
        return Err(DomainError::validation("name", "blank"));
    }

    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(name: &str, nodes: &[NodeId]) -> Role {
        Role::new(
            RoleId::new(),
            name,
            [AdminPermission::ViewNode].into_iter().collect(),
            nodes.iter().copied().collect(),
        )
        .expect("valid role")
    }

    #[test]
    fn a_role_created_without_nodes_is_unrestricted() {
        let role = role("viewer", &[]);

        assert!(!role.restricted_to_nodes());
        assert!(role.node_ids().is_empty());
        assert!(role.grants(AdminPermission::ViewNode));
        assert!(!role.grants(AdminPermission::DeleteNode));
    }

    #[test]
    fn nodes_make_the_role_restricted() {
        let node = NodeId::new();
        let role = role("node-a", &[node]);

        assert!(role.restricted_to_nodes());
        assert!(role.node_ids().contains(&node));
    }

    #[test]
    fn root_admin_name_cannot_be_created_through_the_api() {
        let error = Role::new(
            RoleId::new(),
            ROOT_ADMIN_NAME,
            BTreeSet::new(),
            BTreeSet::new(),
        )
        .expect_err("reserved name");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn blank_role_name_is_rejected() {
        let error = Role::new(RoleId::new(), "  ", BTreeSet::new(), BTreeSet::new())
            .expect_err("blank name");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn root_admin_grants_every_permission() {
        let root = Role::root_admin(RoleId::new());

        assert!(root.is_root_admin());
        for permission in AdminPermission::ALL {
            assert!(root.grants(*permission));
        }
    }

    #[test]
    fn root_admin_cannot_be_renamed() {
        let mut root = Role::root_admin(RoleId::new());

        let error = root.rename("Renamed").expect_err("root admin is protected");

        assert!(matches!(error, DomainError::Forbidden), "{error}");
        assert_eq!(root.name(), ROOT_ADMIN_NAME);
    }

    #[test]
    fn another_role_cannot_take_the_root_admin_name() {
        let mut viewer = role("viewer", &[]);

        let error = viewer.rename(ROOT_ADMIN_NAME).expect_err("reserved");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
        assert_eq!(viewer.name(), "viewer");
    }

    #[test]
    fn removing_the_last_node_keeps_the_role_restricted() {
        let node = NodeId::new();
        let mut restricted = role("node-a", &[node]);

        restricted.remove_node(node);

        assert!(restricted.restricted_to_nodes());
        assert!(restricted.node_ids().is_empty());
    }

    #[test]
    fn explicitly_clearing_node_restrictions_lifts_the_restriction() {
        let node = NodeId::new();
        let mut restricted = role("node-a", &[node]);

        restricted.set_node_restrictions(BTreeSet::new());

        assert!(!restricted.restricted_to_nodes());
    }
}
