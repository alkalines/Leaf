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
    /// The last operation failed; the record carries the reason.
    Error,
    /// The instance is being removed.
    Deleting,
}

impl ServerStatus {
    /// Every status, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::Provisioning,
            Self::Running,
            Self::Stopped,
            Self::Error,
            Self::Deleting,
        ]
    }

    /// The wire form of the status.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Error => "error",
            Self::Deleting => "deleting",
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
            "error" => Ok(Self::Error),
            "deleting" => Ok(Self::Deleting),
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
