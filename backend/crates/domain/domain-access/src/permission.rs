//! The permission vocabulary: `<action> <resource>` strings plus special grants.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A permission a role may grant.
///
/// Every variant renders as `<action> <resource>` so a permission is readable
/// on its own and stable across the API and the database. The Root Admin role
/// bypasses every check; [`Permission::RootAdmin`] exists as the vocabulary's
/// special grant and is only ever held by that built-in role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Permission {
    /// Read the node collection.
    NodeList,
    /// Read one node.
    NodeView,
    /// Register a node.
    NodeCreate,
    /// Change a node.
    NodeUpdate,
    /// Remove a node.
    NodeDelete,
    /// Read allocations.
    AllocationList,
    /// Read one allocation.
    AllocationView,
    /// Create an allocation.
    AllocationCreate,
    /// Change an allocation.
    AllocationUpdate,
    /// Release an allocation.
    AllocationDelete,
    /// Read servers.
    ServerList,
    /// Read one server.
    ServerView,
    /// Create a server.
    ServerCreate,
    /// Change a server.
    ServerUpdate,
    /// Delete a server.
    ServerDelete,
    /// Power a server.
    ServerPower,
    /// Read users.
    UserList,
    /// Read one user.
    UserView,
    /// Create a user.
    UserCreate,
    /// Change a user.
    UserUpdate,
    /// Delete a user.
    UserDelete,
    /// Send a user a password reset link.
    UserResetPassword,
    /// Read roles.
    RoleList,
    /// Read one role.
    RoleView,
    /// Create a role.
    RoleCreate,
    /// Change a role.
    RoleUpdate,
    /// Delete a role.
    RoleDelete,
    /// Assign and remove roles.
    RoleAssign,
    /// Read organizations.
    OrganizationList,
    /// Read one organization.
    OrganizationView,
    /// Create an organization.
    OrganizationCreate,
    /// Change an organization.
    OrganizationUpdate,
    /// Delete an organization.
    OrganizationDelete,
    /// Read API keys.
    ApiKeyList,
    /// Read one API key.
    ApiKeyView,
    /// Create an API key.
    ApiKeyCreate,
    /// Change an API key.
    ApiKeyUpdate,
    /// Revoke an API key.
    ApiKeyDelete,
    /// Read settings.
    SettingsList,
    /// Read one settings section.
    SettingsView,
    /// Change settings.
    SettingsUpdate,
    /// Read SSO provider configuration.
    SsoList,
    /// Read one SSO provider.
    SsoView,
    /// Create an SSO provider.
    SsoCreate,
    /// Change an SSO provider.
    SsoUpdate,
    /// Delete an SSO provider.
    SsoDelete,
    /// Read monitoring data.
    MonitoringView,
    /// Read volumes.
    VolumeList,
    /// Read one volume.
    VolumeView,
    /// Create a volume.
    VolumeCreate,
    /// Change a volume.
    VolumeUpdate,
    /// Delete a volume.
    VolumeDelete,
    /// Read networking resources.
    NetworkList,
    /// Read one networking resource.
    NetworkView,
    /// Create a networking resource.
    NetworkCreate,
    /// Change a networking resource.
    NetworkUpdate,
    /// Delete a networking resource.
    NetworkDelete,
    /// The special grant held only by the Root Admin role.
    RootAdmin,
}

impl Permission {
    /// Every permission in the vocabulary, for the catalog endpoint.
    pub const ALL: &'static [Self] = &[
        Self::NodeList,
        Self::NodeView,
        Self::NodeCreate,
        Self::NodeUpdate,
        Self::NodeDelete,
        Self::AllocationList,
        Self::AllocationView,
        Self::AllocationCreate,
        Self::AllocationUpdate,
        Self::AllocationDelete,
        Self::ServerList,
        Self::ServerView,
        Self::ServerCreate,
        Self::ServerUpdate,
        Self::ServerDelete,
        Self::ServerPower,
        Self::UserList,
        Self::UserView,
        Self::UserCreate,
        Self::UserUpdate,
        Self::UserDelete,
        Self::UserResetPassword,
        Self::RoleList,
        Self::RoleView,
        Self::RoleCreate,
        Self::RoleUpdate,
        Self::RoleDelete,
        Self::RoleAssign,
        Self::OrganizationList,
        Self::OrganizationView,
        Self::OrganizationCreate,
        Self::OrganizationUpdate,
        Self::OrganizationDelete,
        Self::ApiKeyList,
        Self::ApiKeyView,
        Self::ApiKeyCreate,
        Self::ApiKeyUpdate,
        Self::ApiKeyDelete,
        Self::SettingsList,
        Self::SettingsView,
        Self::SettingsUpdate,
        Self::SsoList,
        Self::SsoView,
        Self::SsoCreate,
        Self::SsoUpdate,
        Self::SsoDelete,
        Self::MonitoringView,
        Self::VolumeList,
        Self::VolumeView,
        Self::VolumeCreate,
        Self::VolumeUpdate,
        Self::VolumeDelete,
        Self::NetworkList,
        Self::NetworkView,
        Self::NetworkCreate,
        Self::NetworkUpdate,
        Self::NetworkDelete,
        Self::RootAdmin,
    ];

    /// The canonical `<action> <resource>` string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NodeList => "node list",
            Self::NodeView => "node view",
            Self::NodeCreate => "node create",
            Self::NodeUpdate => "node update",
            Self::NodeDelete => "node delete",
            Self::AllocationList => "allocation list",
            Self::AllocationView => "allocation view",
            Self::AllocationCreate => "allocation create",
            Self::AllocationUpdate => "allocation update",
            Self::AllocationDelete => "allocation delete",
            Self::ServerList => "server list",
            Self::ServerView => "server view",
            Self::ServerCreate => "server create",
            Self::ServerUpdate => "server update",
            Self::ServerDelete => "server delete",
            Self::ServerPower => "server power",
            Self::UserList => "user list",
            Self::UserView => "user view",
            Self::UserCreate => "user create",
            Self::UserUpdate => "user update",
            Self::UserDelete => "user delete",
            Self::UserResetPassword => "user reset-password",
            Self::RoleList => "role list",
            Self::RoleView => "role view",
            Self::RoleCreate => "role create",
            Self::RoleUpdate => "role update",
            Self::RoleDelete => "role delete",
            Self::RoleAssign => "role assign",
            Self::OrganizationList => "organization list",
            Self::OrganizationView => "organization view",
            Self::OrganizationCreate => "organization create",
            Self::OrganizationUpdate => "organization update",
            Self::OrganizationDelete => "organization delete",
            Self::ApiKeyList => "api-key list",
            Self::ApiKeyView => "api-key view",
            Self::ApiKeyCreate => "api-key create",
            Self::ApiKeyUpdate => "api-key update",
            Self::ApiKeyDelete => "api-key delete",
            Self::SettingsList => "settings list",
            Self::SettingsView => "settings view",
            Self::SettingsUpdate => "settings update",
            Self::SsoList => "sso list",
            Self::SsoView => "sso view",
            Self::SsoCreate => "sso create",
            Self::SsoUpdate => "sso update",
            Self::SsoDelete => "sso delete",
            Self::MonitoringView => "monitoring view",
            Self::VolumeList => "volume list",
            Self::VolumeView => "volume view",
            Self::VolumeCreate => "volume create",
            Self::VolumeUpdate => "volume update",
            Self::VolumeDelete => "volume delete",
            Self::NetworkList => "network list",
            Self::NetworkView => "network view",
            Self::NetworkCreate => "network create",
            Self::NetworkUpdate => "network update",
            Self::NetworkDelete => "network delete",
            Self::RootAdmin => "root admin",
        }
    }

    /// The action part of the name.
    #[must_use]
    pub fn action(self) -> &'static str {
        self.as_str()
            .split_once(' ')
            .map_or(self.as_str(), |(action, _)| action)
    }

    /// The resource part of the name.
    #[must_use]
    pub fn resource(self) -> &'static str {
        self.as_str()
            .split_once(' ')
            .map_or("", |(_, resource)| resource)
    }

    /// Whether this permission administers something, which is what makes its
    /// holder an administrator.
    #[must_use]
    pub fn is_administrative(self) -> bool {
        !matches!(self, Self::RootAdmin)
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Permission {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|permission| permission.as_str() == text.trim())
            .ok_or_else(|| DomainError::validation("permission", format!("unknown `{text}`")))
    }
}

impl TryFrom<String> for Permission {
    type Error = DomainError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Permission> for String {
    fn from(permission: Permission) -> Self {
        permission.as_str().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_is_unique_and_named_action_resource() {
        let mut names: Vec<&str> = Permission::ALL.iter().map(|p| p.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Permission::ALL.len());

        for permission in Permission::ALL {
            let name = permission.as_str();
            let (action, resource) = name.split_once(' ').expect("action and resource");
            assert!(!action.is_empty(), "{name}");
            assert!(!resource.is_empty(), "{name}");
        }
    }

    #[test]
    fn every_permission_round_trips_through_text() {
        for permission in Permission::ALL {
            assert_eq!(
                permission.as_str().parse::<Permission>().expect("parses"),
                *permission
            );
        }
    }

    #[test]
    fn an_unknown_permission_is_rejected() {
        assert!("node dance".parse::<Permission>().is_err());
    }
}
