//! Extension status values and lifecycle reports.

use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::manifest::{ExtensionCategory, ExtensionId, Manifest};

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

/// A snapshot of one discovered or installed extension.
#[derive(Debug, Clone)]
pub struct Extension {
    /// Identifier matching the directory name.
    pub id: ExtensionId,
    /// Parsed manifest, absent when discovery failed to read it.
    pub manifest: Option<Manifest>,
    /// Current lifecycle status.
    pub status: ExtensionStatus,
    /// Whether the extension is enabled in persisted state.
    pub enabled: bool,
    /// Effective load order; lower values load first.
    pub load_order: i64,
    /// Effective settings: declared defaults overlaid with saved values.
    pub settings: BTreeMap<String, String>,
    /// Installed readme text when present.
    pub readme: Option<String>,
    /// Newer version advertised by the update source.
    pub update_available: Option<Version>,
}

impl Extension {
    /// The manifest category, when the manifest parsed.
    #[must_use]
    pub fn category(&self) -> Option<ExtensionCategory> {
        self.manifest.as_ref().map(|manifest| manifest.category)
    }
}

/// One extension that loaded successfully during a host start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedExtension {
    /// Identifier of the loaded extension.
    pub id: ExtensionId,
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
}

/// One extension that failed during a host start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// Identifier of the failed extension.
    pub id: ExtensionId,
    /// Recorded error message.
    pub message: String,
    /// Whether the sandbox reported a crash or trap.
    pub crashed: bool,
}

/// Outcome of loading every enabled extension.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// Extensions loaded in load order.
    pub loaded: Vec<LoadedExtension>,
    /// Extensions that failed; the host kept loading the rest.
    pub errors: Vec<LoadError>,
}
