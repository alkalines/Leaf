//! The notification events the panel can deliver and the message each one
//! renders.

use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

/// The closed set of notification kinds, used for installation toggles and
/// per-server preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    /// An account was created.
    AccountCreated,
    /// An account's password was changed.
    PasswordChanged,
    /// A user was added as a subuser of a server.
    SubuserAdded,
    /// A subuser was removed from a server.
    SubuserRemoved,
    /// A server's first install completed.
    InstallCompleted,
    /// A server reinstall completed.
    ReinstallCompleted,
    /// A manual backup completed.
    ManualBackupCompleted,
    /// A scheduled backup completed.
    ScheduledBackupCompleted,
    /// A backup restore completed.
    RestoreCompleted,
    /// A backup restore failed.
    RestoreFailed,
}

impl NotificationKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 10] {
        [
            Self::AccountCreated,
            Self::PasswordChanged,
            Self::SubuserAdded,
            Self::SubuserRemoved,
            Self::InstallCompleted,
            Self::ReinstallCompleted,
            Self::ManualBackupCompleted,
            Self::ScheduledBackupCompleted,
            Self::RestoreCompleted,
            Self::RestoreFailed,
        ]
    }

    /// The stable wire and setting name of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AccountCreated => "account_created",
            Self::PasswordChanged => "password_changed",
            Self::SubuserAdded => "subuser_added",
            Self::SubuserRemoved => "subuser_removed",
            Self::InstallCompleted => "install_completed",
            Self::ReinstallCompleted => "reinstall_completed",
            Self::ManualBackupCompleted => "manual_backup_completed",
            Self::ScheduledBackupCompleted => "scheduled_backup_completed",
            Self::RestoreCompleted => "restore_completed",
            Self::RestoreFailed => "restore_failed",
        }
    }
}

/// One event to deliver to a recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotificationEvent {
    /// An account was created.
    AccountCreated,
    /// An account's password was changed.
    PasswordChanged,
    /// A user was added as a subuser of the named server.
    SubuserAdded {
        /// The server the user was added to.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
    },
    /// A subuser was removed from the named server.
    SubuserRemoved {
        /// The server the user was removed from.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
    },
    /// A server's first install completed.
    InstallCompleted {
        /// The installed server.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
    },
    /// A server reinstall completed.
    ReinstallCompleted {
        /// The reinstalled server.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
    },
    /// A manual backup completed.
    ManualBackupCompleted {
        /// The backed-up server.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
        /// The backup archive that was stored.
        backup: String,
    },
    /// A scheduled backup completed.
    ScheduledBackupCompleted {
        /// The backed-up server.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
        /// The backup archive that was stored.
        backup: String,
    },
    /// A backup restore completed.
    RestoreCompleted {
        /// The restored server.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
    },
    /// A backup restore failed.
    RestoreFailed {
        /// The server whose restore failed.
        server_id: ServerId,
        /// The server's name.
        server_name: String,
        /// Why the restore failed.
        reason: String,
    },
}

impl NotificationEvent {
    /// The kind of the event.
    #[must_use]
    pub fn kind(&self) -> NotificationKind {
        match self {
            Self::AccountCreated => NotificationKind::AccountCreated,
            Self::PasswordChanged => NotificationKind::PasswordChanged,
            Self::SubuserAdded { .. } => NotificationKind::SubuserAdded,
            Self::SubuserRemoved { .. } => NotificationKind::SubuserRemoved,
            Self::InstallCompleted { .. } => NotificationKind::InstallCompleted,
            Self::ReinstallCompleted { .. } => NotificationKind::ReinstallCompleted,
            Self::ManualBackupCompleted { .. } => NotificationKind::ManualBackupCompleted,
            Self::ScheduledBackupCompleted { .. } => NotificationKind::ScheduledBackupCompleted,
            Self::RestoreCompleted { .. } => NotificationKind::RestoreCompleted,
            Self::RestoreFailed { .. } => NotificationKind::RestoreFailed,
        }
    }

    /// The server the event concerns, when it concerns one.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        match self {
            Self::AccountCreated | Self::PasswordChanged => None,
            Self::SubuserAdded { server_id, .. }
            | Self::SubuserRemoved { server_id, .. }
            | Self::InstallCompleted { server_id, .. }
            | Self::ReinstallCompleted { server_id, .. }
            | Self::ManualBackupCompleted { server_id, .. }
            | Self::ScheduledBackupCompleted { server_id, .. }
            | Self::RestoreCompleted { server_id, .. }
            | Self::RestoreFailed { server_id, .. } => Some(*server_id),
        }
    }

    /// Whether the recipient must have a verified address before the event is
    /// delivered.
    ///
    /// Account creation notifies the address the new account registered with,
    /// which cannot be verified yet; every later event requires verification.
    #[must_use]
    pub fn requires_verified_email(&self) -> bool {
        !matches!(self, Self::AccountCreated)
    }

    /// The mail subject line.
    #[must_use]
    pub fn subject(&self) -> String {
        match self {
            Self::AccountCreated => "Your account was created".to_owned(),
            Self::PasswordChanged => "Your password was changed".to_owned(),
            Self::SubuserAdded { server_name, .. } => {
                format!("You were added to server {server_name}")
            }
            Self::SubuserRemoved { server_name, .. } => {
                format!("You were removed from server {server_name}")
            }
            Self::InstallCompleted { server_name, .. } => {
                format!("Server {server_name} finished installing")
            }
            Self::ReinstallCompleted { server_name, .. } => {
                format!("Server {server_name} was reinstalled")
            }
            Self::ManualBackupCompleted { .. } | Self::ScheduledBackupCompleted { .. } => {
                "Backup completed".to_owned()
            }
            Self::RestoreCompleted { server_name, .. } => {
                format!("Server {server_name} restore completed")
            }
            Self::RestoreFailed { server_name, .. } => {
                format!("Server {server_name} restore failed")
            }
        }
    }

    /// The mail body.
    #[must_use]
    pub fn body(&self) -> String {
        match self {
            Self::AccountCreated => "An account was created for this address.".to_owned(),
            Self::PasswordChanged => "The password for this account was changed.".to_owned(),
            Self::SubuserAdded { server_name, .. } => {
                format!("You were added as a subuser of server {server_name}.")
            }
            Self::SubuserRemoved { server_name, .. } => {
                format!("You were removed as a subuser of server {server_name}.")
            }
            Self::InstallCompleted { server_name, .. } => {
                format!("Server {server_name} finished installing.")
            }
            Self::ReinstallCompleted { server_name, .. } => {
                format!("Server {server_name} was reinstalled.")
            }
            Self::ManualBackupCompleted {
                server_name,
                backup,
                ..
            }
            | Self::ScheduledBackupCompleted {
                server_name,
                backup,
                ..
            } => format!("Backup {backup} for server {server_name} completed."),
            Self::RestoreCompleted { server_name, .. } => {
                format!("The backup restore for server {server_name} completed.")
            }
            Self::RestoreFailed {
                server_name,
                reason,
                ..
            } => format!("The backup restore for server {server_name} failed: {reason}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_distinct_name() {
        let names: std::collections::BTreeSet<&str> = NotificationKind::all()
            .iter()
            .map(NotificationKind::as_str)
            .collect();
        assert_eq!(names.len(), NotificationKind::all().len());
    }

    #[test]
    fn server_events_name_the_server_backup_and_failure() {
        let server = ServerId::new();
        let added = NotificationEvent::SubuserAdded {
            server_id: server,
            server_name: "alpha".to_owned(),
        };
        assert!(added.body().contains("alpha"));
        assert_eq!(added.server_id(), Some(server));

        let backup = NotificationEvent::ManualBackupCompleted {
            server_id: server,
            server_name: "alpha".to_owned(),
            backup: "alpha-2026.tar".to_owned(),
        };
        assert!(backup.body().contains("alpha-2026.tar"));

        let failed = NotificationEvent::RestoreFailed {
            server_id: server,
            server_name: "alpha".to_owned(),
            reason: "disk full".to_owned(),
        };
        assert!(failed.body().contains("disk full"));
        assert_eq!(failed.kind(), NotificationKind::RestoreFailed);
    }

    #[test]
    fn only_account_creation_skips_the_verified_address_check() {
        assert!(!NotificationEvent::AccountCreated.requires_verified_email());
        assert!(NotificationEvent::PasswordChanged.requires_verified_email());
    }
}
