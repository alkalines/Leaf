//! The two closed permission vocabularies: administrative role permissions and
//! server subuser permissions.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// Declares a closed permission enum whose wire form is `<action> <resource>`
/// or `<area>.<action>`.
macro_rules! permission_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub enum $name {
            $(
                #[allow(missing_docs)]
                $variant,
            )*
        }

        impl $name {
            /// Every permission in the vocabulary, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The wire form of the permission.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),*
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = DomainError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok(Self::$variant),)*
                    other => Err(DomainError::validation(
                        "permission",
                        format!("unknown permission `{other}`"),
                    )),
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = DomainError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::from_str(&text)
            }
        }

        impl From<$name> for String {
            fn from(permission: $name) -> Self {
                permission.as_str().to_owned()
            }
        }
    };
}

permission_enum!(
    /// A permission an administrative role may grant.
    ///
    /// Standard resources carry `list`, `view`, `create`, `update`, and
    /// `delete`; eggs add import and export; settings, health, activity, logs,
    /// and extensions carry only the actions they have.
    AdminPermission {
        ListServer => "list server",
        ViewServer => "view server",
        CreateServer => "create server",
        UpdateServer => "update server",
        DeleteServer => "delete server",

        ListNode => "list node",
        ViewNode => "view node",
        CreateNode => "create node",
        UpdateNode => "update node",
        DeleteNode => "delete node",

        ListAllocation => "list allocation",
        ViewAllocation => "view allocation",
        CreateAllocation => "create allocation",
        UpdateAllocation => "update allocation",
        DeleteAllocation => "delete allocation",

        ListUser => "list user",
        ViewUser => "view user",
        CreateUser => "create user",
        UpdateUser => "update user",
        DeleteUser => "delete user",

        ListEgg => "list egg",
        ViewEgg => "view egg",
        CreateEgg => "create egg",
        UpdateEgg => "update egg",
        DeleteEgg => "delete egg",
        ImportEgg => "import egg",
        ExportEgg => "export egg",

        ListDatabaseHost => "list databaseHost",
        ViewDatabaseHost => "view databaseHost",
        CreateDatabaseHost => "create databaseHost",
        UpdateDatabaseHost => "update databaseHost",
        DeleteDatabaseHost => "delete databaseHost",

        ListDatabase => "list database",
        ViewDatabase => "view database",
        CreateDatabase => "create database",
        UpdateDatabase => "update database",
        DeleteDatabase => "delete database",

        ListMount => "list mount",
        ViewMount => "view mount",
        CreateMount => "create mount",
        UpdateMount => "update mount",
        DeleteMount => "delete mount",

        ListRole => "list role",
        ViewRole => "view role",
        CreateRole => "create role",
        UpdateRole => "update role",
        DeleteRole => "delete role",

        ListWebhook => "list webhook",
        ViewWebhook => "view webhook",
        CreateWebhook => "create webhook",
        UpdateWebhook => "update webhook",
        DeleteWebhook => "delete webhook",

        ListBackupHost => "list backupHost",
        ViewBackupHost => "view backupHost",
        CreateBackupHost => "create backupHost",
        UpdateBackupHost => "update backupHost",
        DeleteBackupHost => "delete backupHost",

        ListApplicationToken => "list applicationToken",
        ViewApplicationToken => "view applicationToken",
        CreateApplicationToken => "create applicationToken",
        UpdateApplicationToken => "update applicationToken",
        DeleteApplicationToken => "delete applicationToken",

        ViewSettings => "view settings",
        UpdateSettings => "update settings",
        ViewHealth => "view health",
        ViewActivity => "view activity",
        ViewActivityIps => "viewIps activity",
        ViewLog => "view log",
        DeleteLog => "delete log",
        ViewExtension => "view extension",
        CreateExtension => "create extension",
        UpdateExtension => "update extension",
        DeleteExtension => "delete extension",
        ViewPluginList => "viewList plugin",
        CreatePlugin => "create plugin",
        UpdatePlugin => "update plugin",
        DeletePlugin => "delete plugin",
    }
);

permission_enum!(
    /// A permission a server subuser may hold, named `<area>.<action>`.
    ServerPermission {
        WebsocketConnect => "websocket.connect",

        ControlConsole => "control.console",
        ControlStart => "control.start",
        ControlStop => "control.stop",
        ControlRestart => "control.restart",

        FileRead => "file.read",
        FileReadContent => "file.read-content",
        FileCreate => "file.create",
        FileUpdate => "file.update",
        FileDelete => "file.delete",
        FileArchive => "file.archive",
        FileSftp => "file.sftp",

        BackupRead => "backup.read",
        BackupCreate => "backup.create",
        BackupDelete => "backup.delete",
        BackupDownload => "backup.download",
        BackupRestore => "backup.restore",

        ScheduleRead => "schedule.read",
        ScheduleCreate => "schedule.create",
        ScheduleUpdate => "schedule.update",
        ScheduleDelete => "schedule.delete",

        UserRead => "user.read",
        UserCreate => "user.create",
        UserUpdate => "user.update",
        UserDelete => "user.delete",

        DatabaseRead => "database.read",
        DatabaseCreate => "database.create",
        DatabaseUpdate => "database.update",
        DatabaseDelete => "database.delete",
        DatabaseViewPassword => "database.view-password",

        AllocationRead => "allocation.read",
        AllocationCreate => "allocation.create",
        AllocationUpdate => "allocation.update",
        AllocationDelete => "allocation.delete",

        ActivityRead => "activity.read",

        MountRead => "mount.read",
        MountUpdate => "mount.update",

        StartupRead => "startup.read",
        StartupUpdate => "startup.update",
        StartupDockerImage => "startup.docker-image",

        SettingsRename => "settings.rename",
        SettingsDescription => "settings.description",
        SettingsReinstall => "settings.reinstall",
        SettingsChangeIcon => "settings.change-icon",
    }
);

/// The area a [`ServerPermission`] belongs to, as the catalog groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ServerPermissionArea {
    /// Connecting to the server websocket.
    Websocket,
    /// Console and power control.
    Control,
    /// File browser and SFTP.
    File,
    /// Backups.
    Backup,
    /// Schedules.
    Schedule,
    /// Subuser management.
    User,
    /// Databases.
    Database,
    /// Allocations.
    Allocation,
    /// Activity feed.
    Activity,
    /// Mounts.
    Mount,
    /// Startup variables and image.
    Startup,
    /// Server settings.
    Settings,
}

impl ServerPermissionArea {
    /// Every area, in catalog order.
    pub const ALL: &'static [Self] = &[
        Self::Websocket,
        Self::Control,
        Self::File,
        Self::Backup,
        Self::Schedule,
        Self::User,
        Self::Database,
        Self::Allocation,
        Self::Activity,
        Self::Mount,
        Self::Startup,
        Self::Settings,
    ];

    /// The wire name of the area.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Websocket => "websocket",
            Self::Control => "control",
            Self::File => "file",
            Self::Backup => "backup",
            Self::Schedule => "schedule",
            Self::User => "user",
            Self::Database => "database",
            Self::Allocation => "allocation",
            Self::Activity => "activity",
            Self::Mount => "mount",
            Self::Startup => "startup",
            Self::Settings => "settings",
        }
    }
}

impl ServerPermission {
    /// The area this permission belongs to.
    #[must_use]
    pub fn area(self) -> ServerPermissionArea {
        match self {
            Self::WebsocketConnect => ServerPermissionArea::Websocket,

            Self::ControlConsole
            | Self::ControlStart
            | Self::ControlStop
            | Self::ControlRestart => ServerPermissionArea::Control,

            Self::FileRead
            | Self::FileReadContent
            | Self::FileCreate
            | Self::FileUpdate
            | Self::FileDelete
            | Self::FileArchive
            | Self::FileSftp => ServerPermissionArea::File,

            Self::BackupRead
            | Self::BackupCreate
            | Self::BackupDelete
            | Self::BackupDownload
            | Self::BackupRestore => ServerPermissionArea::Backup,

            Self::ScheduleRead
            | Self::ScheduleCreate
            | Self::ScheduleUpdate
            | Self::ScheduleDelete => ServerPermissionArea::Schedule,

            Self::UserRead | Self::UserCreate | Self::UserUpdate | Self::UserDelete => {
                ServerPermissionArea::User
            }

            Self::DatabaseRead
            | Self::DatabaseCreate
            | Self::DatabaseUpdate
            | Self::DatabaseDelete
            | Self::DatabaseViewPassword => ServerPermissionArea::Database,

            Self::AllocationRead
            | Self::AllocationCreate
            | Self::AllocationUpdate
            | Self::AllocationDelete => ServerPermissionArea::Allocation,

            Self::ActivityRead => ServerPermissionArea::Activity,

            Self::MountRead | Self::MountUpdate => ServerPermissionArea::Mount,

            Self::StartupRead | Self::StartupUpdate | Self::StartupDockerImage => {
                ServerPermissionArea::Startup
            }

            Self::SettingsRename
            | Self::SettingsDescription
            | Self::SettingsReinstall
            | Self::SettingsChangeIcon => ServerPermissionArea::Settings,
        }
    }

    /// The catalog grouped by area, every permission present once.
    #[must_use]
    pub fn catalog() -> Vec<(ServerPermissionArea, Vec<Self>)> {
        ServerPermissionArea::ALL
            .iter()
            .map(|area| {
                (
                    *area,
                    Self::ALL
                        .iter()
                        .copied()
                        .filter(|permission| permission.area() == *area)
                        .collect(),
                )
            })
            .collect()
    }
}

/// A validated set of server permissions that always includes
/// [`ServerPermission::WebsocketConnect`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<ServerPermission>", into = "Vec<ServerPermission>")]
pub struct ServerPermissionSet(BTreeSet<ServerPermission>);

impl ServerPermissionSet {
    /// Build a set from known permissions, always including websocket connect.
    #[must_use]
    pub fn new(permissions: impl IntoIterator<Item = ServerPermission>) -> Self {
        let mut set: BTreeSet<ServerPermission> = permissions.into_iter().collect();
        set.insert(ServerPermission::WebsocketConnect);

        Self(set)
    }

    /// Every server permission.
    #[must_use]
    pub fn all() -> Self {
        Self::new(ServerPermission::ALL.iter().copied())
    }

    /// The empty grant: websocket connect alone.
    #[must_use]
    pub fn websocket_only() -> Self {
        Self::new(std::iter::empty())
    }

    /// Build a set from wire names, discarding names outside the vocabulary.
    #[must_use]
    pub fn from_names<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let parsed = names
            .into_iter()
            .filter_map(|name| name.as_ref().parse::<ServerPermission>().ok());

        Self::new(parsed)
    }

    /// Whether the set grants the permission.
    #[must_use]
    pub fn contains(&self, permission: ServerPermission) -> bool {
        self.0.contains(&permission)
    }

    /// The permissions, sorted.
    pub fn iter(&self) -> impl Iterator<Item = ServerPermission> + '_ {
        self.0.iter().copied()
    }

    /// The wire names, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect()
    }

    /// Whether the set grants nothing beyond websocket connect.
    #[must_use]
    pub fn is_websocket_only(&self) -> bool {
        self.0.len() == 1
    }
}

impl From<Vec<ServerPermission>> for ServerPermissionSet {
    fn from(permissions: Vec<ServerPermission>) -> Self {
        Self::new(permissions)
    }
}

impl From<ServerPermissionSet> for Vec<ServerPermission> {
    fn from(set: ServerPermissionSet) -> Self {
        set.0.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_permissions_cover_every_managed_resource() {
        let resources = [
            "server",
            "node",
            "allocation",
            "user",
            "egg",
            "databaseHost",
            "database",
            "mount",
            "role",
            "webhook",
            "backupHost",
            "applicationToken",
        ];

        for resource in resources {
            for action in ["list", "view", "create", "update", "delete"] {
                let text = format!("{action} {resource}");
                assert!(
                    text.parse::<AdminPermission>().is_ok(),
                    "missing permission `{text}`"
                );
            }
        }
    }

    #[test]
    fn admin_permissions_include_every_special_action() {
        let specials = [
            "import egg",
            "export egg",
            "view settings",
            "update settings",
            "view health",
            "view activity",
            "viewIps activity",
            "view log",
            "delete log",
            "view extension",
            "create extension",
            "update extension",
            "delete extension",
        ];

        for special in specials {
            assert!(
                special.parse::<AdminPermission>().is_ok(),
                "missing permission `{special}`"
            );
        }
    }

    #[test]
    fn every_admin_permission_round_trips_through_its_text() {
        for permission in AdminPermission::ALL {
            assert_eq!(
                permission
                    .as_str()
                    .parse::<AdminPermission>()
                    .expect("known"),
                *permission
            );
        }
        assert_eq!(
            AdminPermission::ALL.len(),
            AdminPermission::ALL.iter().collect::<BTreeSet<_>>().len(),
            "no duplicate admin permission strings"
        );
    }

    #[test]
    fn unknown_permission_is_rejected() {
        let error = "fly server"
            .parse::<AdminPermission>()
            .expect_err("unknown");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn server_catalog_lists_every_permission_grouped_by_area() {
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
    }

    #[test]
    fn server_permission_set_always_includes_websocket_connect() {
        let set = ServerPermissionSet::new(std::iter::empty());

        assert!(set.contains(ServerPermission::WebsocketConnect));
        assert!(set.is_websocket_only());
    }

    #[test]
    fn server_permission_set_discards_unknown_names() {
        let set = ServerPermissionSet::from_names(["file.read", "nope.nope"]);
        let mut expected = set.names();
        expected.sort();
        assert_eq!(expected, ["file.read", "websocket.connect"]);
        assert_eq!(set.names().len(), 2, "unknown name was discarded");
    }
}
