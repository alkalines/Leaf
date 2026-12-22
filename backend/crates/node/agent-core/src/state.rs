//! The states an instance on a node moves through.

use std::fmt;

use serde::{Deserialize, Serialize};

/// What a provider reports for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    /// The provider is still creating it.
    Provisioning,
    /// It is starting.
    Starting,
    /// It exists and is powered on.
    Running,
    /// It is stopping.
    Stopping,
    /// It exists and is powered off.
    Stopped,
    /// The last operation failed.
    Error,
    /// It is being removed.
    Deleting,
}

impl InstanceState {
    /// Every state, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::Provisioning,
            Self::Starting,
            Self::Running,
            Self::Stopping,
            Self::Stopped,
            Self::Error,
            Self::Deleting,
        ]
    }

    /// The name the protocol and the logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Error => "error",
            Self::Deleting => "deleting",
        }
    }
}

impl fmt::Display for InstanceState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_distinct_name() {
        let mut names: Vec<&str> = InstanceState::all()
            .iter()
            .map(InstanceState::as_str)
            .collect();

        names.sort_unstable();
        names.dedup();

        assert_eq!(names.len(), InstanceState::all().len());
    }
}
