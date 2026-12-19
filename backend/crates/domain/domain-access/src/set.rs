//! A resolved set of permissions, and how roles combine into one.

use std::collections::BTreeSet;

use crate::permission::Permission;
use crate::role::Role;

/// The effective permissions of an account: the union of its roles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionSet {
    permissions: BTreeSet<Permission>,
    extension_permissions: BTreeSet<String>,
    root: bool,
}

impl PermissionSet {
    /// The empty set, which grants nothing.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Combine a user's roles into one set.
    ///
    /// Root Admin is detected by the special grant or the built-in role name,
    /// so the bypass survives a role that was renamed in storage.
    #[must_use]
    pub fn from_roles(roles: &[Role]) -> Self {
        let mut set = Self::empty();

        for role in roles {
            if role.is_root_admin() || role.grants(Permission::RootAdmin) {
                set.root = true;
            }
            set.permissions.extend(role.permissions().iter().copied());
            set.extension_permissions
                .extend(role.extension_permissions().iter().cloned());
        }

        set
    }

    /// Whether the account is a Root Admin.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.root
    }

    /// Whether the account holds `permission`, directly or by Root Admin.
    #[must_use]
    pub fn allows(&self, permission: Permission) -> bool {
        self.root || self.permissions.contains(&permission)
    }

    /// Whether the account holds the extension-registered permission `name`,
    /// directly or by Root Admin.
    #[must_use]
    pub fn allows_extension(&self, name: &str) -> bool {
        self.root || self.extension_permissions.contains(name)
    }

    /// The extension-registered permissions explicitly held.
    #[must_use]
    pub fn extension_permissions(&self) -> &BTreeSet<String> {
        &self.extension_permissions
    }

    /// Whether the account administers the installation: it holds at least one
    /// permission, or is a Root Admin.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.root || !self.permissions.is_empty() || !self.extension_permissions.is_empty()
    }

    /// The permissions explicitly held, for the API's effective-permission
    /// read.
    pub fn iter(&self) -> impl Iterator<Item = Permission> + '_ {
        self.permissions.iter().copied()
    }

    /// The explicit permissions as a sorted vector.
    #[must_use]
    pub fn to_vec(&self) -> Vec<Permission> {
        self.permissions.iter().copied().collect()
    }

    /// Every permission name the account holds: core first, then extension
    /// names.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .permissions
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect();
        names.extend(self.extension_permissions.iter().cloned());
        names
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use leaf_kernel::id::RoleId;

    use super::*;

    #[test]
    fn roles_combine_into_the_union_of_permissions() {
        let first = Role::new(
            RoleId::new(),
            "First",
            BTreeSet::from([Permission::NodeList]),
            None,
        )
        .expect("valid");
        let second = Role::new(
            RoleId::new(),
            "Second",
            BTreeSet::from([Permission::ServerList]),
            None,
        )
        .expect("valid");

        let set = PermissionSet::from_roles(&[first, second]);

        assert!(set.allows(Permission::NodeList));
        assert!(set.allows(Permission::ServerList));
        assert!(!set.allows(Permission::NodeDelete));
        assert!(set.is_admin());
        assert!(!set.is_root_admin());
    }

    #[test]
    fn root_admin_allows_everything() {
        let set = PermissionSet::from_roles(&[Role::root_admin(RoleId::new())]);

        assert!(set.is_root_admin());
        assert!(set.is_admin());
        assert!(set.allows(Permission::NodeDelete));
        assert!(set.allows(Permission::RootAdmin));
    }

    #[test]
    fn an_empty_set_grants_nothing() {
        let set = PermissionSet::empty();

        assert!(!set.allows(Permission::NodeList));
        assert!(!set.is_admin());
    }

    #[test]
    fn extension_permissions_combine_into_the_effective_set() {
        let role = Role::new(
            RoleId::new(),
            "Auditors",
            BTreeSet::from([Permission::NodeList]),
            None,
        )
        .expect("valid")
        .with_extension_permissions(BTreeSet::from(["audit view".to_owned()]));

        let set = PermissionSet::from_roles(&[role]);

        assert!(set.allows_extension("audit view"));
        assert!(!set.allows_extension("audit delete"));
        assert!(set.is_admin());
        assert!(set.names().contains(&"audit view".to_owned()));
    }
}
