//! The status a node reports, from a fixed set.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// Connection status of a node.
///
/// The set is closed: a value outside it is rejected at the boundary, so the
/// panel never has to render an unknown status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    /// The agent answered recently.
    Online,
    /// The agent has not answered within the liveness window.
    Offline,
    /// An administrator disabled the node.
    Maintenance,
}

impl NodeStatus {
    /// Every status, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Online, Self::Offline, Self::Maintenance]
    }

    /// The wire form of the status.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Maintenance => "maintenance",
        }
    }
}

impl fmt::Display for NodeStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for NodeStatus {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "online" => Ok(Self::Online),
            "offline" => Ok(Self::Offline),
            "maintenance" => Ok(Self::Maintenance),
            other => Err(DomainError::validation(
                "status",
                format!("unknown status `{other}`"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_round_trips_through_its_wire_form() {
        for status in NodeStatus::all() {
            assert_eq!(
                NodeStatus::from_str(status.as_str()).expect("a known status"),
                status
            );
        }
    }

    #[test]
    fn unknown_status_is_rejected() {
        let error = NodeStatus::from_str("rebooting").expect_err("not a status in the set");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "status"),
            "unexpected error: {error}"
        );
    }
}
