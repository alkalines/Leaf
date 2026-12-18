//! The closed server permission vocabulary a subuser may hold, grouped by area.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A permission a server subuser may hold, named `<area>.<action>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ServerPermission {
    /// Connect to the server websocket.
    WebsocketConnect,
    /// Use the server console.
    ControlConsole,
    /// Start the server.
    ControlStart,
    /// Stop the server.
    ControlStop,
    /// Restart the server.
    ControlRestart,
    /// List and read server files.
    FileRead,
    /// Read the content of a server file.
    FileReadContent,
    /// Create server files and directories.
    FileCreate,
    /// Write or rename server files.
    FileUpdate,
    /// Delete server files and directories.
    FileDelete,
    /// Archive and extract server files.
    FileArchive,
    /// Use SFTP on the server.
    FileSftp,
    /// List and read backups.
    BackupRead,
    /// Create a backup.
    BackupCreate,
    /// Delete a backup.
    BackupDelete,
    /// Download a backup.
    BackupDownload,
    /// Restore a backup.
    BackupRestore,
    /// List and read schedules.
    ScheduleRead,
    /// Create a schedule.
    ScheduleCreate,
    /// Change a schedule.
    ScheduleUpdate,
    /// Delete a schedule.
    ScheduleDelete,
    /// List and read subusers.
    UserRead,
    /// Add a subuser.
    UserCreate,
    /// Change a subuser.
    UserUpdate,
    /// Remove a subuser.
    UserDelete,
    /// List and read databases.
    DatabaseRead,
    /// Create a database.
    DatabaseCreate,
    /// Change a database.
    DatabaseUpdate,
    /// Delete a database.
    DatabaseDelete,
    /// View a database password.
    DatabaseViewPassword,
    /// List and read allocations.
    AllocationRead,
    /// Create an allocation.
    AllocationCreate,
    /// Change an allocation.
    AllocationUpdate,
    /// Delete an allocation.
    AllocationDelete,
    /// Read the server activity feed.
    ActivityRead,
    /// Read mounts.
    MountRead,
    /// Change mounts.
    MountUpdate,
    /// Read startup configuration.
    StartupRead,
    /// Change startup variables.
    StartupUpdate,
    /// Change the startup Docker image.
    StartupDockerImage,
    /// Rename the server.
    SettingsRename,
    /// Change the server description.
    SettingsDescription,
    /// Reinstall the server.
    SettingsReinstall,
    /// Change the server icon.
    SettingsChangeIcon,
}

impl ServerPermission {
    /// Every permission in the vocabulary, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::WebsocketConnect,
        Self::ControlConsole,
        Self::ControlStart,
        Self::ControlStop,
        Self::ControlRestart,
        Self::FileRead,
        Self::FileReadContent,
        Self::FileCreate,
        Self::FileUpdate,
        Self::FileDelete,
        Self::FileArchive,
        Self::FileSftp,
        Self::BackupRead,
        Self::BackupCreate,
        Self::BackupDelete,
        Self::BackupDownload,
        Self::BackupRestore,
        Self::ScheduleRead,
        Self::ScheduleCreate,
        Self::ScheduleUpdate,
        Self::ScheduleDelete,
        Self::UserRead,
        Self::UserCreate,
        Self::UserUpdate,
        Self::UserDelete,
        Self::DatabaseRead,
        Self::DatabaseCreate,
        Self::DatabaseUpdate,
        Self::DatabaseDelete,
        Self::DatabaseViewPassword,
        Self::AllocationRead,
        Self::AllocationCreate,
        Self::AllocationUpdate,
        Self::AllocationDelete,
        Self::ActivityRead,
        Self::MountRead,
        Self::MountUpdate,
        Self::StartupRead,
        Self::StartupUpdate,
        Self::StartupDockerImage,
        Self::SettingsRename,
        Self::SettingsDescription,
        Self::SettingsReinstall,
        Self::SettingsChangeIcon,
    ];

    /// The wire form of the permission.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebsocketConnect => "websocket.connect",
            Self::ControlConsole => "control.console",
            Self::ControlStart => "control.start",
            Self::ControlStop => "control.stop",
            Self::ControlRestart => "control.restart",
            Self::FileRead => "file.read",
            Self::FileReadContent => "file.read-content",
            Self::FileCreate => "file.create",
            Self::FileUpdate => "file.update",
            Self::FileDelete => "file.delete",
            Self::FileArchive => "file.archive",
            Self::FileSftp => "file.sftp",
            Self::BackupRead => "backup.read",
            Self::BackupCreate => "backup.create",
            Self::BackupDelete => "backup.delete",
            Self::BackupDownload => "backup.download",
            Self::BackupRestore => "backup.restore",
            Self::ScheduleRead => "schedule.read",
            Self::ScheduleCreate => "schedule.create",
            Self::ScheduleUpdate => "schedule.update",
            Self::ScheduleDelete => "schedule.delete",
            Self::UserRead => "user.read",
            Self::UserCreate => "user.create",
            Self::UserUpdate => "user.update",
            Self::UserDelete => "user.delete",
            Self::DatabaseRead => "database.read",
            Self::DatabaseCreate => "database.create",
            Self::DatabaseUpdate => "database.update",
            Self::DatabaseDelete => "database.delete",
            Self::DatabaseViewPassword => "database.view-password",
            Self::AllocationRead => "allocation.read",
            Self::AllocationCreate => "allocation.create",
            Self::AllocationUpdate => "allocation.update",
            Self::AllocationDelete => "allocation.delete",
            Self::ActivityRead => "activity.read",
            Self::MountRead => "mount.read",
            Self::MountUpdate => "mount.update",
            Self::StartupRead => "startup.read",
            Self::StartupUpdate => "startup.update",
            Self::StartupDockerImage => "startup.docker-image",
            Self::SettingsRename => "settings.rename",
            Self::SettingsDescription => "settings.description",
            Self::SettingsReinstall => "settings.reinstall",
            Self::SettingsChangeIcon => "settings.change-icon",
        }
    }

    /// The area this permission belongs to.
    #[must_use]
    pub const fn area(self) -> ServerPermissionArea {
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

    /// Whether the permission only reads state.
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        matches!(
            self,
            Self::WebsocketConnect
                | Self::FileRead
                | Self::FileReadContent
                | Self::BackupRead
                | Self::BackupDownload
                | Self::ScheduleRead
                | Self::UserRead
                | Self::DatabaseRead
                | Self::AllocationRead
                | Self::ActivityRead
                | Self::MountRead
                | Self::StartupRead
        )
    }
}

impl fmt::Display for ServerPermission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ServerPermission {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|permission| permission.as_str() == text.trim())
            .ok_or_else(|| DomainError::validation("permission", format!("unknown `{text}`")))
    }
}

impl TryFrom<String> for ServerPermission {
    type Error = DomainError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ServerPermission> for String {
    fn from(permission: ServerPermission) -> Self {
        permission.as_str().to_owned()
    }
}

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
    pub const fn as_str(self) -> &'static str {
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

/// A validated set of server permissions that always includes
/// [`ServerPermission::WebsocketConnect`].
///
/// Besides the built-in vocabulary, the set may hold permission names
/// registered by enabled extensions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<String>", into = "Vec<String>")]
pub struct ServerPermissionSet {
    core: BTreeSet<ServerPermission>,
    extension: BTreeSet<String>,
}

impl ServerPermissionSet {
    /// Build a set from known permissions, always including websocket connect.
    #[must_use]
    pub fn new(permissions: impl IntoIterator<Item = ServerPermission>) -> Self {
        let mut set: BTreeSet<ServerPermission> = permissions.into_iter().collect();
        set.insert(ServerPermission::WebsocketConnect);

        Self {
            core: set,
            extension: BTreeSet::new(),
        }
    }

    /// Build a set from core permissions plus extension-registered names.
    #[must_use]
    pub fn with_extensions(
        permissions: impl IntoIterator<Item = ServerPermission>,
        extensions: impl IntoIterator<Item = String>,
    ) -> Self {
        let mut set = Self::new(permissions);
        set.extension.extend(extensions);
        set
    }

    /// Every server permission.
    #[must_use]
    pub fn all() -> Self {
        Self::new(ServerPermission::ALL.iter().copied())
    }

    /// The read-only grant used by demo accounts.
    #[must_use]
    pub fn read_only() -> Self {
        Self::new(
            ServerPermission::ALL
                .iter()
                .copied()
                .filter(|permission| permission.is_read_only()),
        )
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

    /// Build a set from wire names, accepting registered extension permission
    /// names and discarding everything else.
    #[must_use]
    pub fn from_names_with_extensions<I, S>(names: I, registered: &BTreeSet<String>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut core = Vec::new();
        let mut extension = Vec::new();
        for name in names {
            let name = name.as_ref();
            if let Ok(permission) = name.parse::<ServerPermission>() {
                core.push(permission);
            } else if registered.contains(name) {
                extension.push(name.to_owned());
            }
        }

        Self::with_extensions(core, extension)
    }

    /// Rebuild a stored set, keeping every non-core name as an extension
    /// permission so disabling an extension never drops stored grants.
    #[must_use]
    pub fn from_stored_names<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut core = Vec::new();
        let mut extension = Vec::new();
        for name in names {
            let name = name.as_ref();
            if let Ok(permission) = name.parse::<ServerPermission>() {
                core.push(permission);
            } else {
                extension.push(name.to_owned());
            }
        }

        Self::with_extensions(core, extension)
    }

    /// Whether the set grants the permission.
    #[must_use]
    pub fn contains(&self, permission: ServerPermission) -> bool {
        self.core.contains(&permission)
    }

    /// Whether the set grants the extension-registered permission `name`.
    #[must_use]
    pub fn contains_extension(&self, name: &str) -> bool {
        self.extension.contains(name)
    }

    /// The built-in permissions, sorted.
    pub fn iter(&self) -> impl Iterator<Item = ServerPermission> + '_ {
        self.core.iter().copied()
    }

    /// The extension-registered permission names, sorted.
    pub fn extension_names(&self) -> impl Iterator<Item = &String> + '_ {
        self.extension.iter()
    }

    /// The wire names: built-in permissions first, then extension names.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .core
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect();
        names.extend(self.extension.iter().cloned());
        names
    }

    /// Whether the set grants nothing beyond websocket connect.
    #[must_use]
    pub fn is_websocket_only(&self) -> bool {
        self.core.len() == 1 && self.extension.is_empty()
    }
}

impl From<Vec<ServerPermission>> for ServerPermissionSet {
    fn from(permissions: Vec<ServerPermission>) -> Self {
        Self::new(permissions)
    }
}

impl From<ServerPermissionSet> for Vec<ServerPermission> {
    fn from(set: ServerPermissionSet) -> Self {
        set.core.into_iter().collect()
    }
}

impl From<Vec<String>> for ServerPermissionSet {
    fn from(names: Vec<String>) -> Self {
        Self::from_stored_names(names)
    }
}

impl From<ServerPermissionSet> for Vec<String> {
    fn from(set: ServerPermissionSet) -> Self {
        set.names()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_server_permission_round_trips_through_text() {
        for permission in ServerPermission::ALL {
            assert_eq!(
                permission
                    .as_str()
                    .parse::<ServerPermission>()
                    .expect("known"),
                *permission
            );
        }
    }

    #[test]
    fn an_unknown_server_permission_is_rejected() {
        assert!("fly.server".parse::<ServerPermission>().is_err());
    }

    #[test]
    fn server_catalog_lists_every_permission_grouped_by_area() {
        let catalog = ServerPermission::catalog();

        let listed: Vec<ServerPermission> = catalog
            .iter()
            .flat_map(|(_, permissions)| permissions.iter().copied())
            .collect();

        assert_eq!(listed.len(), ServerPermission::ALL.len());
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

    #[test]
    fn registered_extension_permissions_are_accepted_and_round_trip() {
        let registered = BTreeSet::from(["audit.read".to_owned()]);
        let set = ServerPermissionSet::from_names_with_extensions(
            ["file.read", "audit.read", "audit.nope"],
            &registered,
        );

        assert!(set.contains(ServerPermission::FileRead));
        assert!(set.contains_extension("audit.read"));
        assert!(!set.contains_extension("audit.nope"));
        assert!(set.names().contains(&"audit.read".to_owned()));

        let stored: Vec<String> = set.clone().into();
        let restored = ServerPermissionSet::from(stored);
        assert_eq!(set.names(), restored.names());
    }
}
