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
    /// Open a terminal session on a node.
    NodeTerminal,
    /// Rebuild a node's DHCP configuration.
    DhcpRebuild,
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
    /// Read administrator API credentials.
    ApiCredentialList,
    /// Read one administrator API credential.
    ApiCredentialView,
    /// Create an administrator API credential.
    ApiCredentialCreate,
    /// Change an administrator API credential.
    ApiCredentialUpdate,
    /// Revoke an administrator API credential.
    ApiCredentialDelete,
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
    /// Read media templates, ISOs, and distributions.
    MediaList,
    /// Read one media record.
    MediaView,
    /// Create a media record.
    MediaCreate,
    /// Change a media record.
    MediaUpdate,
    /// Delete a media record.
    MediaDelete,
    /// Read storage pools, servers, and disks.
    StorageList,
    /// Read one storage record.
    StorageView,
    /// Create a storage record.
    StorageCreate,
    /// Change a storage record.
    StorageUpdate,
    /// Delete a storage record.
    StorageDelete,
    /// Read IP pools and IPv6 subnets.
    IpPoolList,
    /// Read one IP pool.
    IpPoolView,
    /// Create an IP pool.
    IpPoolCreate,
    /// Change an IP pool.
    IpPoolUpdate,
    /// Delete an IP pool.
    IpPoolDelete,
    /// Read DNS servers, zones, and records.
    DnsList,
    /// Read one DNS record.
    DnsView,
    /// Create a DNS record.
    DnsCreate,
    /// Change a DNS record.
    DnsUpdate,
    /// Delete a DNS record.
    DnsDelete,
    /// Read VPCs, subnets, and security groups.
    VpcList,
    /// Read one VPC resource.
    VpcView,
    /// Create a VPC resource.
    VpcCreate,
    /// Change a VPC resource.
    VpcUpdate,
    /// Delete a VPC resource.
    VpcDelete,
    /// Read firewall plans and rules.
    FirewallList,
    /// Read one firewall rule.
    FirewallView,
    /// Create a firewall rule.
    FirewallCreate,
    /// Change a firewall rule.
    FirewallUpdate,
    /// Delete a firewall rule.
    FirewallDelete,
    /// Read backup destinations, plans, and records.
    BackupList,
    /// Read one backup.
    BackupView,
    /// Create a backup.
    BackupCreate,
    /// Change a backup.
    BackupUpdate,
    /// Delete a backup.
    BackupDelete,
    /// Read plans.
    PlanList,
    /// Read one plan.
    PlanView,
    /// Create a plan.
    PlanCreate,
    /// Change a plan.
    PlanUpdate,
    /// Delete a plan.
    PlanDelete,
    /// Read audit and activity logs.
    LogList,
    /// Read one log record.
    LogView,
    /// Delete panel log files.
    LogDelete,
    /// Read database hosts.
    DatabaseList,
    /// Read one database host.
    DatabaseView,
    /// Create a database host.
    DatabaseCreate,
    /// Change a database host.
    DatabaseUpdate,
    /// Delete a database host.
    DatabaseDelete,
    /// Read notices.
    NoticeList,
    /// Read one notice.
    NoticeView,
    /// Create a notice.
    NoticeCreate,
    /// Change a notice.
    NoticeUpdate,
    /// Delete a notice.
    NoticeDelete,
    /// Read email settings and templates.
    EmailList,
    /// Read one email template.
    EmailView,
    /// Change email settings or templates.
    EmailUpdate,
    /// Read recipes and hooks.
    RecipeList,
    /// Read one recipe or hook.
    RecipeView,
    /// Create a recipe or hook.
    RecipeCreate,
    /// Change a recipe or hook.
    RecipeUpdate,
    /// Delete a recipe or hook.
    RecipeDelete,
    /// Read panel operations and information.
    PanelView,
    /// Change panel operations.
    PanelUpdate,
    /// Read the panel health checks.
    HealthView,
    /// Read import sources.
    ImportList,
    /// Read one import source.
    ImportView,
    /// Create an import source.
    ImportCreate,
    /// Change an import source.
    ImportUpdate,
    /// Delete an import source.
    ImportDelete,
    /// Read baremetal records.
    BaremetalList,
    /// Read one baremetal record.
    BaremetalView,
    /// Create a baremetal record.
    BaremetalCreate,
    /// Change a baremetal record.
    BaremetalUpdate,
    /// Delete a baremetal record.
    BaremetalDelete,
    /// Read load balancers.
    LoadBalancerList,
    /// Read one load balancer.
    LoadBalancerView,
    /// Create a load balancer.
    LoadBalancerCreate,
    /// Change a load balancer.
    LoadBalancerUpdate,
    /// Delete a load balancer.
    LoadBalancerDelete,
    /// Read passthrough devices.
    PassthroughList,
    /// Read one passthrough device.
    PassthroughView,
    /// Create a passthrough device.
    PassthroughCreate,
    /// Change a passthrough device.
    PassthroughUpdate,
    /// Delete a passthrough device.
    PassthroughDelete,
    /// Read server tools (containers, files, SFTP, terminal).
    ToolsList,
    /// Read one tool resource.
    ToolsView,
    /// Create a tool resource.
    ToolsCreate,
    /// Change a tool resource.
    ToolsUpdate,
    /// Delete a tool resource.
    ToolsDelete,
    /// Read node groups and clustering state.
    ClusteringList,
    /// Read one clustering record.
    ClusteringView,
    /// Create a clustering record.
    ClusteringCreate,
    /// Change a clustering record.
    ClusteringUpdate,
    /// Delete a clustering record.
    ClusteringDelete,
    /// Read server subusers.
    SubuserList,
    /// Read one subuser.
    SubuserView,
    /// Add a subuser.
    SubuserCreate,
    /// Change a subuser.
    SubuserUpdate,
    /// Remove a subuser.
    SubuserDelete,
    /// Read eggs.
    EggList,
    /// Read one egg.
    EggView,
    /// Create an egg.
    EggCreate,
    /// Change an egg or its variables.
    EggUpdate,
    /// Delete an egg.
    EggDelete,
    /// Read mounts.
    MountList,
    /// Read one mount.
    MountView,
    /// Create a mount.
    MountCreate,
    /// Change a mount.
    MountUpdate,
    /// Delete a mount.
    MountDelete,
    /// Read extensions.
    ExtensionList,
    /// Read one extension.
    ExtensionView,
    /// Import or install an extension.
    ExtensionCreate,
    /// Change, enable, disable, update, or reorder an extension.
    ExtensionUpdate,
    /// Uninstall an extension.
    ExtensionDelete,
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
        Self::NodeTerminal,
        Self::DhcpRebuild,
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
        Self::ApiCredentialList,
        Self::ApiCredentialView,
        Self::ApiCredentialCreate,
        Self::ApiCredentialUpdate,
        Self::ApiCredentialDelete,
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
        Self::MediaList,
        Self::MediaView,
        Self::MediaCreate,
        Self::MediaUpdate,
        Self::MediaDelete,
        Self::StorageList,
        Self::StorageView,
        Self::StorageCreate,
        Self::StorageUpdate,
        Self::StorageDelete,
        Self::IpPoolList,
        Self::IpPoolView,
        Self::IpPoolCreate,
        Self::IpPoolUpdate,
        Self::IpPoolDelete,
        Self::DnsList,
        Self::DnsView,
        Self::DnsCreate,
        Self::DnsUpdate,
        Self::DnsDelete,
        Self::VpcList,
        Self::VpcView,
        Self::VpcCreate,
        Self::VpcUpdate,
        Self::VpcDelete,
        Self::FirewallList,
        Self::DatabaseList,
        Self::DatabaseView,
        Self::DatabaseCreate,
        Self::DatabaseUpdate,
        Self::DatabaseDelete,
        Self::FirewallView,
        Self::FirewallCreate,
        Self::FirewallUpdate,
        Self::FirewallDelete,
        Self::BackupList,
        Self::BackupView,
        Self::BackupCreate,
        Self::BackupUpdate,
        Self::BackupDelete,
        Self::PlanList,
        Self::PlanView,
        Self::PlanCreate,
        Self::PlanUpdate,
        Self::PlanDelete,
        Self::LogList,
        Self::LogView,
        Self::LogDelete,
        Self::NoticeList,
        Self::NoticeView,
        Self::NoticeCreate,
        Self::NoticeUpdate,
        Self::NoticeDelete,
        Self::EmailList,
        Self::EmailView,
        Self::EmailUpdate,
        Self::RecipeList,
        Self::RecipeView,
        Self::RecipeCreate,
        Self::RecipeUpdate,
        Self::RecipeDelete,
        Self::PanelView,
        Self::PanelUpdate,
        Self::HealthView,
        Self::ImportList,
        Self::ImportView,
        Self::ImportCreate,
        Self::ImportUpdate,
        Self::ImportDelete,
        Self::BaremetalList,
        Self::BaremetalView,
        Self::BaremetalCreate,
        Self::BaremetalUpdate,
        Self::BaremetalDelete,
        Self::LoadBalancerList,
        Self::LoadBalancerView,
        Self::LoadBalancerCreate,
        Self::LoadBalancerUpdate,
        Self::LoadBalancerDelete,
        Self::PassthroughList,
        Self::PassthroughView,
        Self::PassthroughCreate,
        Self::PassthroughUpdate,
        Self::PassthroughDelete,
        Self::ToolsList,
        Self::ToolsView,
        Self::ToolsCreate,
        Self::ToolsUpdate,
        Self::ToolsDelete,
        Self::ClusteringList,
        Self::ClusteringView,
        Self::ClusteringCreate,
        Self::ClusteringUpdate,
        Self::ClusteringDelete,
        Self::SubuserList,
        Self::SubuserView,
        Self::SubuserCreate,
        Self::SubuserUpdate,
        Self::SubuserDelete,
        Self::EggList,
        Self::EggView,
        Self::EggCreate,
        Self::EggUpdate,
        Self::EggDelete,
        Self::MountList,
        Self::MountView,
        Self::MountCreate,
        Self::MountUpdate,
        Self::MountDelete,
        Self::ExtensionList,
        Self::ExtensionView,
        Self::ExtensionCreate,
        Self::ExtensionUpdate,
        Self::ExtensionDelete,
        Self::RootAdmin,
    ];

    /// The canonical `<action> <resource>` string.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per permission in the closed vocabulary"
    )]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NodeList => "node list",
            Self::NodeView => "node view",
            Self::NodeCreate => "node create",
            Self::NodeUpdate => "node update",
            Self::NodeDelete => "node delete",
            Self::NodeTerminal => "node terminal",
            Self::DhcpRebuild => "dhcp rebuild",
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
            Self::ApiCredentialList => "api-credential list",
            Self::ApiCredentialView => "api-credential view",
            Self::ApiCredentialCreate => "api-credential create",
            Self::ApiCredentialUpdate => "api-credential update",
            Self::ApiCredentialDelete => "api-credential delete",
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
            Self::MediaList => "media list",
            Self::MediaView => "media view",
            Self::MediaCreate => "media create",
            Self::MediaUpdate => "media update",
            Self::MediaDelete => "media delete",
            Self::StorageList => "storage list",
            Self::StorageView => "storage view",
            Self::StorageCreate => "storage create",
            Self::StorageUpdate => "storage update",
            Self::StorageDelete => "storage delete",
            Self::IpPoolList => "ip-pool list",
            Self::IpPoolView => "ip-pool view",
            Self::IpPoolCreate => "ip-pool create",
            Self::IpPoolUpdate => "ip-pool update",
            Self::IpPoolDelete => "ip-pool delete",
            Self::DnsList => "dns list",
            Self::DnsView => "dns view",
            Self::DnsCreate => "dns create",
            Self::DnsUpdate => "dns update",
            Self::DnsDelete => "dns delete",
            Self::VpcList => "vpc list",
            Self::VpcView => "vpc view",
            Self::DatabaseList => "database list",
            Self::DatabaseView => "database view",
            Self::DatabaseCreate => "database create",
            Self::DatabaseUpdate => "database update",
            Self::DatabaseDelete => "database delete",
            Self::VpcCreate => "vpc create",
            Self::VpcUpdate => "vpc update",
            Self::VpcDelete => "vpc delete",
            Self::FirewallList => "firewall list",
            Self::FirewallView => "firewall view",
            Self::FirewallCreate => "firewall create",
            Self::FirewallUpdate => "firewall update",
            Self::FirewallDelete => "firewall delete",
            Self::BackupList => "backup list",
            Self::BackupView => "backup view",
            Self::BackupCreate => "backup create",
            Self::BackupUpdate => "backup update",
            Self::BackupDelete => "backup delete",
            Self::PlanList => "plan list",
            Self::PlanView => "plan view",
            Self::PlanCreate => "plan create",
            Self::PlanUpdate => "plan update",
            Self::PlanDelete => "plan delete",
            Self::LogList => "log list",
            Self::LogView => "log view",
            Self::LogDelete => "log delete",
            Self::NoticeList => "notice list",
            Self::NoticeView => "notice view",
            Self::NoticeCreate => "notice create",
            Self::NoticeUpdate => "notice update",
            Self::NoticeDelete => "notice delete",
            Self::EmailList => "email list",
            Self::EmailView => "email view",
            Self::EmailUpdate => "email update",
            Self::RecipeList => "recipe list",
            Self::RecipeView => "recipe view",
            Self::RecipeCreate => "recipe create",
            Self::RecipeUpdate => "recipe update",
            Self::RecipeDelete => "recipe delete",
            Self::PanelView => "panel view",
            Self::PanelUpdate => "panel update",
            Self::HealthView => "health view",
            Self::ImportList => "import list",
            Self::ImportView => "import view",
            Self::ImportCreate => "import create",
            Self::ImportUpdate => "import update",
            Self::ImportDelete => "import delete",
            Self::BaremetalList => "baremetal list",
            Self::BaremetalView => "baremetal view",
            Self::BaremetalCreate => "baremetal create",
            Self::BaremetalUpdate => "baremetal update",
            Self::BaremetalDelete => "baremetal delete",
            Self::LoadBalancerList => "load-balancer list",
            Self::LoadBalancerView => "load-balancer view",
            Self::LoadBalancerCreate => "load-balancer create",
            Self::LoadBalancerUpdate => "load-balancer update",
            Self::LoadBalancerDelete => "load-balancer delete",
            Self::PassthroughList => "passthrough list",
            Self::PassthroughView => "passthrough view",
            Self::PassthroughCreate => "passthrough create",
            Self::PassthroughUpdate => "passthrough update",
            Self::PassthroughDelete => "passthrough delete",
            Self::ToolsList => "tools list",
            Self::ToolsView => "tools view",
            Self::ToolsCreate => "tools create",
            Self::ToolsUpdate => "tools update",
            Self::ToolsDelete => "tools delete",
            Self::ClusteringList => "clustering list",
            Self::ClusteringView => "clustering view",
            Self::ClusteringCreate => "clustering create",
            Self::ClusteringUpdate => "clustering update",
            Self::ClusteringDelete => "clustering delete",
            Self::SubuserList => "subuser list",
            Self::SubuserView => "subuser view",
            Self::SubuserCreate => "subuser create",
            Self::SubuserUpdate => "subuser update",
            Self::SubuserDelete => "subuser delete",
            Self::EggList => "egg list",
            Self::EggView => "egg view",
            Self::EggCreate => "egg create",
            Self::EggUpdate => "egg update",
            Self::EggDelete => "egg delete",
            Self::MountList => "mount list",
            Self::MountView => "mount view",
            Self::MountCreate => "mount create",
            Self::MountUpdate => "mount update",
            Self::MountDelete => "mount delete",
            Self::ExtensionList => "extension list",
            Self::ExtensionView => "extension view",
            Self::ExtensionCreate => "extension create",
            Self::ExtensionUpdate => "extension update",
            Self::ExtensionDelete => "extension delete",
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

    #[test]
    fn node_terminal_and_dhcp_rebuild_are_grantable_permissions() {
        assert_eq!(
            "node terminal".parse::<Permission>().expect("parses"),
            Permission::NodeTerminal
        );
        assert_eq!(
            "dhcp rebuild".parse::<Permission>().expect("parses"),
            Permission::DhcpRebuild
        );
    }
}
