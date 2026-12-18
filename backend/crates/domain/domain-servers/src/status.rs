//! The states a server moves through.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The state of a server instance.
///
/// The set is closed and the transitions live in [`crate::server::Server`], so
/// a caller cannot invent a state the panel does not know how to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    /// The instance is being created on its node.
    Provisioning,
    /// The instance exists and is powered on.
    Running,
    /// The instance exists and is powered off.
    Stopped,
    /// An administrator suspended the server.
    Suspended,
    /// The last operation failed; the record carries the reason.
    Error,
    /// The instance is being removed.
    Deleting,
    /// The instance's OS is being reinstalled.
    Rebuilding,
    /// The instance is being cloned to a new server.
    Cloning,
    /// The instance is being moved to another node.
    Migrating,
    /// The instance's resources are being changed.
    Resizing,
    /// The instance is booted into the rescue image.
    Rescuing,
    /// The egg install script is running.
    Installing,
    /// The initial install failed.
    InstallFailed,
    /// A reinstall failed.
    ReinstallFailed,
    /// The instance's disks are being restored from a backup.
    RestoringBackup,
}

impl ServerStatus {
    /// Every status, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 15] {
        [
            Self::Provisioning,
            Self::Running,
            Self::Stopped,
            Self::Suspended,
            Self::Error,
            Self::Deleting,
            Self::Rebuilding,
            Self::Cloning,
            Self::Migrating,
            Self::Resizing,
            Self::Rescuing,
            Self::Installing,
            Self::InstallFailed,
            Self::ReinstallFailed,
            Self::RestoringBackup,
        ]
    }

    /// Whether the status is one of the transient operation states a server
    /// enters while a long-running lifecycle action runs.
    #[must_use]
    pub fn is_operation(&self) -> bool {
        matches!(
            self,
            Self::Rebuilding
                | Self::Cloning
                | Self::Migrating
                | Self::Resizing
                | Self::Rescuing
                | Self::Installing
                | Self::RestoringBackup
        )
    }

    /// The wire form of the status.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Suspended => "suspended",
            Self::Error => "error",
            Self::Deleting => "deleting",
            Self::Rebuilding => "rebuilding",
            Self::Cloning => "cloning",
            Self::Migrating => "migrating",
            Self::Resizing => "resizing",
            Self::Rescuing => "rescuing",
            Self::Installing => "installing",
            Self::InstallFailed => "install_failed",
            Self::ReinstallFailed => "reinstall_failed",
            Self::RestoringBackup => "restoring_backup",
        }
    }
}

impl fmt::Display for ServerStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ServerStatus {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "provisioning" => Ok(Self::Provisioning),
            "running" => Ok(Self::Running),
            "stopped" => Ok(Self::Stopped),
            "suspended" => Ok(Self::Suspended),
            "error" => Ok(Self::Error),
            "deleting" => Ok(Self::Deleting),
            "rebuilding" => Ok(Self::Rebuilding),
            "cloning" => Ok(Self::Cloning),
            "migrating" => Ok(Self::Migrating),
            "resizing" => Ok(Self::Resizing),
            "rescuing" => Ok(Self::Rescuing),
            "installing" => Ok(Self::Installing),
            "install_failed" => Ok(Self::InstallFailed),
            "reinstall_failed" => Ok(Self::ReinstallFailed),
            "restoring_backup" => Ok(Self::RestoringBackup),
            other => Err(DomainError::validation(
                "status",
                format!("unknown server status `{other}`"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_round_trips_through_its_wire_form() {
        for status in ServerStatus::all() {
            assert_eq!(
                ServerStatus::from_str(status.as_str()).expect("a known status"),
                status
            );
        }
    }

    #[test]
    fn unknown_status_is_rejected() {
        let error = ServerStatus::from_str("paused").expect_err("not a server status");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "status"),
            "unexpected error: {error}"
        );
    }
}
