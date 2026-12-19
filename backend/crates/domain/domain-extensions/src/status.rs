//! Extension lifecycle status values.

use serde::{Deserialize, Serialize};

/// Lifecycle state of one extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ExtensionStatus {
    /// Known from the hub or an upload but not present in the extensions
    /// directory.
    NotInstalled,
    /// Installed and not enabled.
    Disabled,
    /// Installed and enabled.
    Enabled,
    /// Loading failed for a reason other than a sandbox crash.
    Errored {
        /// Why the extension failed.
        message: String,
    },
    /// The manifest does not support this panel or extension API version.
    Incompatible {
        /// Which compatibility requirement failed.
        message: String,
    },
    /// The sandboxed module trapped, panicked, or exceeded its limits.
    Crashed {
        /// What the sandbox reported.
        message: String,
    },
}

impl ExtensionStatus {
    /// Whether the status represents a failed extension.
    #[must_use]
    pub fn is_failed(&self) -> bool {
        matches!(
            self,
            Self::Errored { .. } | Self::Incompatible { .. } | Self::Crashed { .. }
        )
    }

    /// The failure message, when the status carries one.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        match self {
            Self::Errored { message }
            | Self::Incompatible { message }
            | Self::Crashed { message } => Some(message),
            Self::NotInstalled | Self::Disabled | Self::Enabled => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healthy_statuses_have_no_message() {
        for status in [
            ExtensionStatus::NotInstalled,
            ExtensionStatus::Disabled,
            ExtensionStatus::Enabled,
        ] {
            assert!(!status.is_failed());
            assert_eq!(status.message(), None);
        }
    }

    #[test]
    fn failed_statuses_report_their_message() {
        let failed = [
            ExtensionStatus::Errored {
                message: "bad manifest".into(),
            },
            ExtensionStatus::Incompatible {
                message: "unsupported API".into(),
            },
            ExtensionStatus::Crashed {
                message: "trap".into(),
            },
        ];
        for status in failed {
            assert!(status.is_failed());
            assert!(status.message().is_some());
        }
    }
}
