//! Node-local configuration model: bootstrap, applied bookkeeping, and the
//! versioned file root.

use std::fmt;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::document::{DesiredConfig, validate_non_blank, validate_path};
use crate::error::{ConfigError, FieldError, desired_validation_error};
use crate::secret::{contains_secret_value, redacted};

/// Schema version written to and accepted from the node configuration file.
pub const SCHEMA_VERSION: u32 = 1;

/// Provider endpoints owned by the node's bootstrap section.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderEndpoints {
    incus_socket: PathBuf,
    wings_url: String,
    shim_bind: String,
    firewall_state_path: PathBuf,
}

impl fmt::Debug for ProviderEndpoints {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let incus_socket = self.incus_socket.to_string_lossy();
        let firewall_state_path = self.firewall_state_path.to_string_lossy();
        formatter
            .debug_struct("ProviderEndpoints")
            .field("incus_socket", &redacted(&incus_socket))
            .field("wings_url", &redacted(&self.wings_url))
            .field("shim_bind", &redacted(&self.shim_bind))
            .field("firewall_state_path", &redacted(&firewall_state_path))
            .finish()
    }
}

impl ProviderEndpoints {
    /// Creates provider endpoints after validating them.
    ///
    /// # Errors
    /// Returns field errors when a value is blank or looks like a secret.
    pub fn new(
        incus_socket: impl Into<PathBuf>,
        wings_url: impl Into<String>,
        shim_bind: impl Into<String>,
        firewall_state_path: impl Into<PathBuf>,
    ) -> Result<Self, Vec<FieldError>> {
        let endpoints = Self {
            incus_socket: incus_socket.into(),
            wings_url: wings_url.into(),
            shim_bind: shim_bind.into(),
            firewall_state_path: firewall_state_path.into(),
        };
        let errors = endpoints.validate_fields();
        if errors.is_empty() {
            Ok(endpoints)
        } else {
            Err(errors)
        }
    }

    /// The Incus daemon socket path.
    #[must_use]
    pub fn incus_socket(&self) -> &Path {
        &self.incus_socket
    }

    /// The `Wings` fork base URL.
    #[must_use]
    pub fn wings_url(&self) -> &str {
        &self.wings_url
    }

    /// The address the `Wings` shim binds.
    #[must_use]
    pub fn shim_bind(&self) -> &str {
        &self.shim_bind
    }

    /// The path where the firewall executor persists its state.
    #[must_use]
    pub fn firewall_state_path(&self) -> &Path {
        &self.firewall_state_path
    }

    /// Validates the endpoints with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        validate_path(&mut errors, "incus_socket", &self.incus_socket);
        validate_non_blank(&mut errors, "wings_url", &self.wings_url);
        validate_non_blank(&mut errors, "shim_bind", &self.shim_bind);
        validate_path(
            &mut errors,
            "firewall_state_path",
            &self.firewall_state_path,
        );
        errors
    }
}

impl Default for ProviderEndpoints {
    /// Deployment defaults for a node that has not written its configuration
    /// file yet.
    fn default() -> Self {
        Self {
            incus_socket: PathBuf::from("/var/lib/incus/unix.socket"),
            wings_url: "http://127.0.0.1:8082".to_owned(),
            shim_bind: "127.0.0.1:8081".to_owned(),
            firewall_state_path: PathBuf::from("/var/lib/leaf/firewall-state.json"),
        }
    }
}

/// Node-owned bootstrap settings that a panel push never changes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootstrapConfig {
    node_id: String,
    listen: String,
    pki_dir: PathBuf,
    state_dir: PathBuf,
    panel_url: String,
    credential_ref: String,
    providers: ProviderEndpoints,
}

impl fmt::Debug for BootstrapConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pki_dir = self.pki_dir.to_string_lossy();
        let state_dir = self.state_dir.to_string_lossy();
        formatter
            .debug_struct("BootstrapConfig")
            .field("node_id", &redacted(&self.node_id))
            .field("listen", &redacted(&self.listen))
            .field("pki_dir", &redacted(&pki_dir))
            .field("state_dir", &redacted(&state_dir))
            .field("panel_url", &redacted(&self.panel_url))
            .field("credential_ref", &redacted(&self.credential_ref))
            .field("providers", &self.providers)
            .finish()
    }
}

impl BootstrapConfig {
    /// Creates a bootstrap section after validating it.
    ///
    /// The credential is a reference (a path or name), never a secret value.
    ///
    /// # Errors
    /// Returns field errors when a value is blank or looks like a secret.
    pub fn new(
        node_id: impl Into<String>,
        listen: impl Into<String>,
        pki_dir: impl Into<PathBuf>,
        state_dir: impl Into<PathBuf>,
        panel_url: impl Into<String>,
        credential_ref: impl Into<String>,
        providers: ProviderEndpoints,
    ) -> Result<Self, Vec<FieldError>> {
        let bootstrap = Self {
            node_id: node_id.into(),
            listen: listen.into(),
            pki_dir: pki_dir.into(),
            state_dir: state_dir.into(),
            panel_url: panel_url.into(),
            credential_ref: credential_ref.into(),
            providers,
        };
        let errors = bootstrap.validate_fields();
        if errors.is_empty() {
            Ok(bootstrap)
        } else {
            Err(errors)
        }
    }

    /// Validates the bootstrap section.
    ///
    /// # Errors
    /// Returns field errors when a value is blank or looks like a secret.
    pub fn validate(&self) -> Result<(), Vec<FieldError>> {
        let errors = self.validate_fields();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// The node's identity in the panel.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// The address the node port listens on.
    #[must_use]
    pub fn listen(&self) -> &str {
        &self.listen
    }

    /// The directory holding the node's certificates and keys.
    #[must_use]
    pub fn pki_dir(&self) -> &Path {
        &self.pki_dir
    }

    /// The directory holding node-local runtime state.
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The panel base URL the node connects to.
    #[must_use]
    pub fn panel_url(&self) -> &str {
        &self.panel_url
    }

    /// A reference to the node credential, never the credential itself.
    #[must_use]
    pub fn credential_ref(&self) -> &str {
        &self.credential_ref
    }

    /// The provider endpoints.
    #[must_use]
    pub fn providers(&self) -> &ProviderEndpoints {
        &self.providers
    }

    /// Validates the bootstrap section with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "node_id", &self.node_id);
        validate_non_blank(&mut errors, "listen", &self.listen);
        validate_path(&mut errors, "pki_dir", &self.pki_dir);
        validate_path(&mut errors, "state_dir", &self.state_dir);
        validate_non_blank(&mut errors, "panel_url", &self.panel_url);
        validate_non_blank(&mut errors, "credential_ref", &self.credential_ref);
        errors.extend(
            self.providers
                .validate_fields()
                .into_iter()
                .map(|error| error.with_prefix("providers")),
        );
        errors
    }
}

impl Default for BootstrapConfig {
    /// Deployment defaults for a node that has not written its configuration
    /// file yet.
    fn default() -> Self {
        Self {
            node_id: "node-1".to_owned(),
            listen: "0.0.0.0:7171".to_owned(),
            pki_dir: PathBuf::from("/etc/leaf/pki"),
            state_dir: PathBuf::from("/var/lib/leaf"),
            panel_url: "http://127.0.0.1:8080".to_owned(),
            credential_ref: "/etc/leaf/node-credential".to_owned(),
            providers: ProviderEndpoints::default(),
        }
    }
}

/// One configuration subsystem applied in a fixed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Subsystem {
    /// Named data roots.
    DataRoots,
    /// Storage pools bound to data roots.
    Pools,
    /// Networks and subnets.
    Network,
    /// Firewall filtering.
    Firewall,
    /// Feature toggles.
    Features,
}

impl Subsystem {
    /// Every subsystem in apply order.
    pub const ALL: [Self; 5] = [
        Self::DataRoots,
        Self::Pools,
        Self::Network,
        Self::Firewall,
        Self::Features,
    ];

    /// The stable snake-case name used in errors and status documents.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DataRoots => "data_roots",
            Self::Pools => "pools",
            Self::Network => "network",
            Self::Firewall => "firewall",
            Self::Features => "features",
        }
    }
}
/// Apply status of one configuration subsystem.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum SubsystemStatus {
    /// The subsystem applied the revision.
    Applied,
    /// The subsystem failed to apply the revision.
    Failed {
        /// Why the subsystem failed.
        reason: String,
    },
    /// The subsystem could not roll back and is degraded.
    Degraded {
        /// Why the subsystem is degraded.
        reason: String,
    },
}

impl fmt::Debug for SubsystemStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Applied => formatter.write_str("Applied"),
            Self::Failed { reason } => formatter
                .debug_struct("Failed")
                .field("reason", &redacted(reason))
                .finish(),
            Self::Degraded { reason } => formatter
                .debug_struct("Degraded")
                .field("reason", &redacted(reason))
                .finish(),
        }
    }
}

/// Per-subsystem apply status recorded with the applied revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubsystemStatuses {
    data_roots: SubsystemStatus,
    pools: SubsystemStatus,
    network: SubsystemStatus,
    firewall: SubsystemStatus,
    features: SubsystemStatus,
}

impl SubsystemStatuses {
    /// Statuses for a revision where every subsystem applied.
    #[must_use]
    pub fn all_applied() -> Self {
        Self {
            data_roots: SubsystemStatus::Applied,
            pools: SubsystemStatus::Applied,
            network: SubsystemStatus::Applied,
            firewall: SubsystemStatus::Applied,
            features: SubsystemStatus::Applied,
        }
    }

    /// Status of the data roots subsystem.
    #[must_use]
    pub fn data_roots(&self) -> &SubsystemStatus {
        &self.data_roots
    }

    /// Status of the storage pools subsystem.
    #[must_use]
    pub fn pools(&self) -> &SubsystemStatus {
        &self.pools
    }

    /// Status of the network subsystem.
    #[must_use]
    pub fn network(&self) -> &SubsystemStatus {
        &self.network
    }

    /// Status of the firewall subsystem.
    #[must_use]
    pub fn firewall(&self) -> &SubsystemStatus {
        &self.firewall
    }

    /// Status of the features subsystem.
    #[must_use]
    pub fn features(&self) -> &SubsystemStatus {
        &self.features
    }
    /// The status recorded for `subsystem`.
    #[must_use]
    pub fn status(&self, subsystem: Subsystem) -> &SubsystemStatus {
        match subsystem {
            Subsystem::DataRoots => &self.data_roots,
            Subsystem::Pools => &self.pools,
            Subsystem::Network => &self.network,
            Subsystem::Firewall => &self.firewall,
            Subsystem::Features => &self.features,
        }
    }

    /// Records the status of `subsystem`.
    pub(crate) fn set(&mut self, subsystem: Subsystem, status: SubsystemStatus) {
        match subsystem {
            Subsystem::DataRoots => self.data_roots = status,
            Subsystem::Pools => self.pools = status,
            Subsystem::Network => self.network = status,
            Subsystem::Firewall => self.firewall = status,
            Subsystem::Features => self.features = status,
        }
    }
}

/// Node-written bookkeeping for the last applied desired revision.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppliedState {
    revision: u64,
    digest: String,
    #[serde(default)]
    applied_at: Option<Timestamp>,
    #[serde(default)]
    subsystems: Option<SubsystemStatuses>,
}

impl fmt::Debug for AppliedState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppliedState")
            .field("revision", &self.revision)
            .field("digest", &redacted(&self.digest))
            .field("applied_at", &self.applied_at)
            .field("subsystems", &self.subsystems)
            .finish()
    }
}

impl AppliedState {
    /// Validates the applied bookkeeping for embedded secret values.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if contains_secret_value(&self.digest) {
            errors.push(FieldError::invalid(
                "digest",
                "must not contain a secret value",
            ));
        }
        if let Some(subsystems) = &self.subsystems {
            for subsystem in Subsystem::ALL {
                if let SubsystemStatus::Failed { reason } | SubsystemStatus::Degraded { reason } =
                    subsystems.status(subsystem)
                    && contains_secret_value(reason)
                {
                    errors.push(FieldError::invalid(
                        format!("subsystems.{}.reason", subsystem.as_str()),
                        "must not contain a secret value",
                    ));
                }
            }
        }
        errors
    }

    /// The initial bookkeeping before any desired revision is applied.
    #[must_use]
    pub(crate) fn initial() -> Self {
        Self {
            revision: 0,
            digest: String::new(),
            applied_at: None,
            subsystems: None,
        }
    }

    /// Bookkeeping for a revision whose subsystems all applied.
    #[must_use]
    pub(crate) fn applied(revision: u64, digest: String, now: Timestamp) -> Self {
        Self {
            revision,
            digest,
            applied_at: Some(now),
            subsystems: Some(SubsystemStatuses::all_applied()),
        }
    }

    /// Replaces the per-subsystem statuses while keeping the revision,
    /// digest, and apply time.
    #[must_use]
    pub(crate) fn with_subsystems(mut self, subsystems: SubsystemStatuses) -> Self {
        self.subsystems = Some(subsystems);
        self
    }

    /// Bookkeeping for a static snapshot that records `revision` and `digest`
    /// without an apply timestamp.
    #[must_use]
    pub(crate) fn recorded(revision: u64, digest: String) -> Self {
        Self {
            revision,
            digest,
            applied_at: None,
            subsystems: None,
        }
    }

    /// The applied desired revision.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The digest of the applied desired revision.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// When the revision was applied, if it ever was.
    #[must_use]
    pub fn applied_at(&self) -> Option<Timestamp> {
        self.applied_at
    }

    /// Per-subsystem apply statuses, if a revision was applied.
    #[must_use]
    pub fn subsystems(&self) -> Option<&SubsystemStatuses> {
        self.subsystems.as_ref()
    }
}

/// The complete node-local configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    schema_version: u32,
    bootstrap: BootstrapConfig,
    desired: Option<DesiredConfig>,
    applied: AppliedState,
}

impl NodeConfig {
    /// Starts a configuration with the current schema version and no desired
    /// revision.
    #[must_use]
    pub fn new(bootstrap: BootstrapConfig) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            bootstrap,
            desired: None,
            applied: AppliedState::initial(),
        }
    }

    /// The schema version recorded in the file.
    #[must_use]
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// The node-owned bootstrap section.
    #[must_use]
    pub fn bootstrap(&self) -> &BootstrapConfig {
        &self.bootstrap
    }

    /// The last accepted desired document, if any.
    #[must_use]
    pub fn desired(&self) -> Option<&DesiredConfig> {
        self.desired.as_ref()
    }

    /// The applied-revision bookkeeping.
    #[must_use]
    pub fn applied(&self) -> &AppliedState {
        &self.applied
    }

    /// Rejects a configuration written with another schema version.
    pub(crate) fn check_schema_version(&self) -> Result<(), ConfigError> {
        if self.schema_version == SCHEMA_VERSION {
            Ok(())
        } else {
            Err(ConfigError::UnsupportedSchemaVersion {
                found: self.schema_version,
                supported: SCHEMA_VERSION,
            })
        }
    }

    /// Validates the schema version, bootstrap section, and desired document.
    pub(crate) fn validate(&self) -> Result<(), ConfigError> {
        self.check_schema_version()?;
        let bootstrap_errors = self.bootstrap.validate_fields();
        if !bootstrap_errors.is_empty() {
            return Err(ConfigError::InvalidBootstrap {
                errors: bootstrap_errors,
            });
        }
        if let Some(desired) = &self.desired {
            desired.validate(None).map_err(desired_validation_error)?;
        }
        let applied_errors = self.applied.validate_fields();
        if !applied_errors.is_empty() {
            return Err(ConfigError::InvalidApplied {
                errors: applied_errors,
            });
        }
        Ok(())
    }

    /// Recomputes and records the digest of the stored desired document.
    pub(crate) fn refresh_desired_digest(&mut self) {
        if let Some(desired) = self.desired.as_mut() {
            let digest = desired.digest();
            desired.set_digest(digest);
        }
    }

    /// Replaces the bootstrap section.
    pub(crate) fn replace_bootstrap(&mut self, bootstrap: BootstrapConfig) {
        self.bootstrap = bootstrap;
    }

    /// Replaces the accepted desired document.
    pub(crate) fn set_desired(&mut self, desired: Option<DesiredConfig>) {
        self.desired = desired;
    }

    /// Replaces the applied bookkeeping.
    pub(crate) fn set_applied(&mut self, applied: AppliedState) {
        self.applied = applied;
    }
}
