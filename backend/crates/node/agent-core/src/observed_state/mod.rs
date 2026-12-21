//! Observed state: the node-owned facts the panel reconciles against desired
//! intent, with a monotonic revision, bounded replay journal, and delta stream.
//!
//! The node maintains one [`ObservedState`] per boot. Every change is recorded
//! as an [`ObservedDelta`] carrying the next strictly increasing revision; the
//! tracker keeps a bounded journal so a reconnecting panel can replay the
//! deltas it has not acknowledged yet, and falls back to a full snapshot when
//! the boot id changed or the acknowledged revision left the journal.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use tokio::sync::broadcast;

use crate::capabilities::CapabilitySnapshot;
use crate::kind::InstanceKind;

mod secret;
/// How many deltas the replay journal keeps by default.
pub const DEFAULT_JOURNAL_CAPACITY: usize = 1_024;

/// How long between periodic full snapshots by default.
pub const DEFAULT_RESYNC_INTERVAL: Duration = Duration::from_secs(300);

/// The identity of one node boot.
///
/// The boot id changes every time the node process starts; the panel discards
/// its revision chain and asks for a fresh snapshot when it changes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BootId(String);

impl BootId {
    /// Parse and canonicalize a UUID boot id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `value` is not a UUID.
    pub fn parse(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        let parsed = uuid::Uuid::parse_str(&value)
            .map_err(|_| DomainError::validation("boot_id", format!("`{value}` is not a UUID")))?;
        Ok(Self(parsed.to_string()))
    }

    /// Generate a fresh boot id for a node start.
    #[must_use]
    pub fn generate() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    /// The canonical UUID string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BootId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The observed lifecycle of one instance, independent of panel server status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObservedLifecycle {
    /// The provider is creating the instance.
    Creating,
    /// An operating system or game is being installed.
    Installing,
    /// The instance is powering on.
    Starting,
    /// The instance is powered on.
    Running,
    /// The instance is powering off.
    Stopping,
    /// The instance is powered off.
    Stopped,
    /// The last operation failed.
    Failed,
    /// The instance is being restored from a backup.
    Restoring,
    /// The instance is being removed.
    Deleting,
    /// The provider could not determine the lifecycle.
    Unknown,
}

impl ObservedLifecycle {
    /// Every lifecycle, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 10] {
        [
            Self::Creating,
            Self::Installing,
            Self::Starting,
            Self::Running,
            Self::Stopping,
            Self::Stopped,
            Self::Failed,
            Self::Restoring,
            Self::Deleting,
            Self::Unknown,
        ]
    }

    /// The `snake_case` name the protocol and logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Installing => "installing",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Restoring => "restoring",
            Self::Deleting => "deleting",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for ObservedLifecycle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ObservedLifecycle {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "creating" => Ok(Self::Creating),
            "installing" => Ok(Self::Installing),
            "starting" => Ok(Self::Starting),
            "running" => Ok(Self::Running),
            "stopping" => Ok(Self::Stopping),
            "stopped" => Ok(Self::Stopped),
            "failed" => Ok(Self::Failed),
            "restoring" => Ok(Self::Restoring),
            "deleting" => Ok(Self::Deleting),
            "unknown" => Ok(Self::Unknown),
            other => Err(DomainError::validation(
                "lifecycle",
                format!("unknown observed lifecycle `{other}`"),
            )),
        }
    }
}

/// One instance as the node observes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedInstance {
    provider_id: String,
    kind: InstanceKind,
    lifecycle: ObservedLifecycle,
    operation_id: Option<String>,
    progress: Option<u8>,
    step: Option<String>,
    updated_at: Timestamp,
}

impl ObservedInstance {
    /// Build an observed instance record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the provider id is blank.
    pub fn new(
        provider_id: impl Into<String>,
        kind: InstanceKind,
        lifecycle: ObservedLifecycle,
        updated_at: Timestamp,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        require_text("provider_id", &provider_id)?;
        Ok(Self {
            provider_id,
            kind,
            lifecycle,
            operation_id: None,
            progress: None,
            step: None,
            updated_at,
        })
    }

    /// Attach the in-flight operation and its progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the operation id or step is
    /// blank or the progress exceeds 100.
    pub fn with_operation(
        mut self,
        operation_id: impl Into<String>,
        progress: Option<u8>,
        step: Option<&str>,
    ) -> Result<Self, DomainError> {
        let operation_id = operation_id.into();
        require_text("operation_id", &operation_id)?;
        validate_progress(progress)?;
        if let Some(step) = step {
            require_text("step", step)?;
            self.step = Some(step.to_owned());
        }
        self.operation_id = Some(operation_id);
        self.progress = progress;
        Ok(self)
    }

    /// Move the record to a new observed lifecycle.
    #[must_use]
    pub fn with_lifecycle(mut self, lifecycle: ObservedLifecycle, updated_at: Timestamp) -> Self {
        self.lifecycle = lifecycle;
        self.updated_at = updated_at;
        self
    }

    /// The provider-assigned instance identifier.
    #[must_use]
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    /// The instance kind.
    #[must_use]
    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// The observed lifecycle.
    #[must_use]
    pub fn lifecycle(&self) -> ObservedLifecycle {
        self.lifecycle
    }

    /// The operation currently running against the instance, if any.
    #[must_use]
    pub fn operation_id(&self) -> Option<&str> {
        self.operation_id.as_deref()
    }

    /// The operation's progress percentage, when known.
    #[must_use]
    pub fn progress(&self) -> Option<u8> {
        self.progress
    }

    /// The operation's current step, when known.
    #[must_use]
    pub fn step(&self) -> Option<&str> {
        self.step.as_deref()
    }

    /// When the record last changed.
    #[must_use]
    pub fn updated_at(&self) -> Timestamp {
        self.updated_at
    }
}

/// Health of one configured data root as observed on the node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedDataRoot {
    name: String,
    available: bool,
    writable: bool,
    capacity_bytes: u64,
    free_bytes: u64,
    reason: Option<String>,
}

impl ObservedDataRoot {
    /// Build a data-root health record after validating its invariants.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or reason is blank,
    /// free space exceeds capacity, an available root is not writable, or an
    /// unavailable root carries no reason.
    pub fn new(
        name: impl Into<String>,
        available: bool,
        writable: bool,
        capacity_bytes: u64,
        free_bytes: u64,
        reason: Option<String>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        require_text("name", &name)?;
        if free_bytes > capacity_bytes {
            return Err(DomainError::validation(
                "free_bytes",
                "free space exceeds capacity",
            ));
        }
        if available && !writable {
            return Err(DomainError::validation(
                "available",
                "an available root must be writable",
            ));
        }
        if let Some(reason) = &reason {
            require_text("reason", reason)?;
        }
        if !available && reason.is_none() {
            return Err(DomainError::validation(
                "reason",
                "an unavailable root requires a reason",
            ));
        }
        Ok(Self {
            name,
            available,
            writable,
            capacity_bytes,
            free_bytes,
            reason,
        })
    }

    /// The configured root name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the root can accept new placement.
    #[must_use]
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether the filesystem accepted a write probe.
    #[must_use]
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Total filesystem capacity in bytes.
    #[must_use]
    pub fn capacity_bytes(&self) -> u64 {
        self.capacity_bytes
    }

    /// Free filesystem space in bytes.
    #[must_use]
    pub fn free_bytes(&self) -> u64 {
        self.free_bytes
    }

    /// Why the root is not available, when it is not.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// Whether the node is enforcing its firewall policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirewallEnforcement {
    /// The firewall executor enforces the current policy.
    Enforced,
    /// The firewall executor cannot enforce the policy.
    Unavailable {
        /// Why enforcement is unavailable.
        reason: String,
    },
}

impl FirewallEnforcement {
    /// Build an unavailable enforcement state with a non-blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the reason is blank.
    pub fn unavailable(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        require_text("reason", &reason)?;
        Ok(Self::Unavailable { reason })
    }

    /// The `snake_case` state name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Enforced => "enforced",
            Self::Unavailable { .. } => "unavailable",
        }
    }

    /// Whether the firewall is enforced.
    #[must_use]
    pub fn is_enforced(&self) -> bool {
        matches!(self, Self::Enforced)
    }

    /// Why enforcement is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Enforced => None,
            Self::Unavailable { reason } => Some(reason),
        }
    }
}

/// The apply status of the node's last accepted configuration revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppliedConfigStatus {
    /// Every subsystem applied.
    Applied,
    /// Some subsystems applied with a degradation.
    Degraded {
        /// Why the apply degraded.
        reason: String,
    },
    /// The apply failed and the previous revision stayed active.
    Failed {
        /// Why the apply failed.
        reason: String,
    },
    /// The revision applies only after a node restart.
    RestartRequired {
        /// Which field requires the restart.
        reason: String,
    },
}

impl AppliedConfigStatus {
    /// The `snake_case` status name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Degraded { .. } => "degraded",
            Self::Failed { .. } => "failed",
            Self::RestartRequired { .. } => "restart_required",
        }
    }

    /// The status reason, when the status carries one.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Applied => None,
            Self::Degraded { reason }
            | Self::Failed { reason }
            | Self::RestartRequired { reason } => Some(reason),
        }
    }
}

/// The configuration revision the node has applied and its status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedConfigState {
    revision: u64,
    digest: String,
    status: AppliedConfigStatus,
}

impl AppliedConfigState {
    /// Build an applied-configuration record after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the digest or status reason is
    /// blank.
    pub fn new(
        revision: u64,
        digest: impl Into<String>,
        status: AppliedConfigStatus,
    ) -> Result<Self, DomainError> {
        let digest = digest.into();
        require_text("digest", &digest)?;
        if let Some(reason) = status.reason() {
            require_text("reason", reason)?;
        }
        Ok(Self {
            revision,
            digest,
            status,
        })
    }

    /// The applied desired revision.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The digest of the applied revision.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The apply status.
    #[must_use]
    pub fn status(&self) -> &AppliedConfigStatus {
        &self.status
    }
}

/// Overall health of the node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeHealth {
    /// Every provider and subsystem is ready.
    Healthy,
    /// The node works with a degraded subsystem.
    Degraded {
        /// Why the node is degraded.
        reason: String,
    },
    /// The node cannot serve its instances.
    Unhealthy {
        /// Why the node is unhealthy.
        reason: String,
    },
}

impl NodeHealth {
    /// The `snake_case` health name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded { .. } => "degraded",
            Self::Unhealthy { .. } => "unhealthy",
        }
    }

    /// The health reason, when the node is not healthy.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Healthy => None,
            Self::Degraded { reason } | Self::Unhealthy { reason } => Some(reason),
        }
    }
}

/// The full observed state of a node at one revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedState {
    boot_id: BootId,
    revision: u64,
    health: NodeHealth,
    software_versions: BTreeMap<String, String>,
    capabilities: CapabilitySnapshot,
    data_roots: Vec<ObservedDataRoot>,
    firewall: FirewallEnforcement,
    applied_config: Option<AppliedConfigState>,
    instances: Vec<ObservedInstance>,
}

impl ObservedState {
    /// Build the initial observed state at revision zero.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when two instances share a kind and
    /// provider id, two data roots share a name, or a health reason is blank.
    #[expect(
        clippy::too_many_arguments,
        reason = "the constructor mirrors the observed-state fields one-to-one"
    )]
    pub fn new(
        boot_id: BootId,
        health: NodeHealth,
        software_versions: BTreeMap<String, String>,
        capabilities: CapabilitySnapshot,
        data_roots: Vec<ObservedDataRoot>,
        firewall: FirewallEnforcement,
        applied_config: Option<AppliedConfigState>,
        instances: Vec<ObservedInstance>,
    ) -> Result<Self, DomainError> {
        if let Some(reason) = health.reason() {
            require_text("health", reason)?;
        }
        validate_firewall_state(&firewall)?;
        validate_software_versions(&software_versions)?;
        validate_capabilities(&capabilities)?;
        validate_unique_roots(&data_roots)?;
        validate_unique_instances(&instances)?;
        Ok(Self {
            boot_id,
            revision: 0,
            health,
            software_versions,
            capabilities,
            data_roots,
            firewall,
            applied_config,
            instances,
        })
    }

    /// The boot id this state belongs to.
    #[must_use]
    pub fn boot_id(&self) -> &BootId {
        &self.boot_id
    }

    /// The monotonic state revision.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The node health.
    #[must_use]
    pub fn health(&self) -> &NodeHealth {
        &self.health
    }

    /// The software versions reported by the node.
    #[must_use]
    pub fn software_versions(&self) -> &BTreeMap<String, String> {
        &self.software_versions
    }

    /// The capability snapshot.
    #[must_use]
    pub fn capabilities(&self) -> &CapabilitySnapshot {
        &self.capabilities
    }

    /// The data-root health records.
    #[must_use]
    pub fn data_roots(&self) -> &[ObservedDataRoot] {
        &self.data_roots
    }

    /// The firewall enforcement status.
    #[must_use]
    pub fn firewall(&self) -> &FirewallEnforcement {
        &self.firewall
    }

    /// The applied configuration, when a revision was applied.
    #[must_use]
    pub fn applied_config(&self) -> Option<&AppliedConfigState> {
        self.applied_config.as_ref()
    }

    /// The observed instance records.
    #[must_use]
    pub fn instances(&self) -> &[ObservedInstance] {
        &self.instances
    }

    /// Build a healthy state with no data roots, applied config, or instances.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the public constructor accepts an owned capability snapshot from callers that build it inline"
    )]
    #[must_use]
    pub fn healthy(
        boot_id: BootId,
        software_versions: BTreeMap<String, String>,
        capabilities: CapabilitySnapshot,
        firewall: FirewallEnforcement,
    ) -> Self {
        Self {
            boot_id,
            revision: 0,
            health: NodeHealth::Healthy,
            software_versions: sanitize_software_versions(software_versions),
            capabilities: sanitize_capabilities(&capabilities),
            data_roots: Vec::new(),
            firewall: sanitize_firewall(firewall),
            applied_config: None,
            instances: Vec::new(),
        }
    }
}

/// One change to record, before the tracker assigns its revision.
///
/// The variants are private so every change passes through a validating
/// constructor; the tracker turns it into an [`ObservedDelta`] carrying the
/// next revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedChange(Change);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    InstanceUpserted(ObservedInstance),
    InstanceRemoved {
        provider_id: String,
        kind: InstanceKind,
    },
    HealthChanged(NodeHealth),
    SoftwareVersionsChanged(BTreeMap<String, String>),
    CapabilitiesChanged(CapabilitySnapshot),
    DataRootsChanged(Vec<ObservedDataRoot>),
    FirewallChanged(FirewallEnforcement),
    AppliedConfigChanged(Option<AppliedConfigState>),
    OperationProgress {
        kind: InstanceKind,
        provider_id: String,
        operation_id: String,
        progress: Option<u8>,
        step: Option<String>,
    },
}

impl ObservedChange {
    /// Record that an instance was created or changed.
    #[must_use]
    pub fn instance_upserted(instance: ObservedInstance) -> Self {
        Self(Change::InstanceUpserted(instance))
    }

    /// Record that an instance no longer exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the provider id is blank.
    pub fn instance_removed(
        provider_id: impl Into<String>,
        kind: InstanceKind,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        require_text("provider_id", &provider_id)?;
        Ok(Self(Change::InstanceRemoved { provider_id, kind }))
    }

    /// Record a change in overall node health.
    #[must_use]
    pub fn health_changed(health: NodeHealth) -> Self {
        Self(Change::HealthChanged(sanitize_health(health)))
    }

    /// Record the node's full software-version map.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a key or value looks like a
    /// secret.
    pub fn software_versions_changed(
        versions: BTreeMap<String, String>,
    ) -> Result<Self, DomainError> {
        validate_software_versions(&versions)?;
        Ok(Self(Change::SoftwareVersionsChanged(versions)))
    }

    /// Record a new capability snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a capability reason looks like
    /// a secret.
    pub fn capabilities_changed(capabilities: CapabilitySnapshot) -> Result<Self, DomainError> {
        validate_capabilities(&capabilities)?;
        Ok(Self(Change::CapabilitiesChanged(capabilities)))
    }

    /// Record the node's current data-root health records.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when two roots share a name.
    pub fn data_roots_changed(data_roots: Vec<ObservedDataRoot>) -> Result<Self, DomainError> {
        validate_unique_roots(&data_roots)?;
        Ok(Self(Change::DataRootsChanged(data_roots)))
    }

    /// Record a change in firewall enforcement.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the reason is blank or looks
    /// like a secret.
    pub fn firewall_changed(firewall: FirewallEnforcement) -> Result<Self, DomainError> {
        validate_firewall_value(&firewall)?;
        Ok(Self(Change::FirewallChanged(firewall)))
    }

    /// Record a change in the applied configuration.
    #[must_use]
    pub fn applied_config_changed(applied_config: Option<AppliedConfigState>) -> Self {
        Self(Change::AppliedConfigChanged(applied_config))
    }

    /// Record progress of an operation on one instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the provider id, operation id,
    /// or step is blank, or the progress exceeds 100.
    pub fn operation_progress(
        kind: InstanceKind,
        provider_id: impl Into<String>,
        operation_id: impl Into<String>,
        progress: Option<u8>,
        step: Option<&str>,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        let operation_id = operation_id.into();
        require_text("provider_id", &provider_id)?;
        require_text("operation_id", &operation_id)?;
        validate_progress(progress)?;
        let step = match step {
            Some(step) => {
                require_text("step", step)?;
                Some(step.to_owned())
            }
            None => None,
        };
        Ok(Self(Change::OperationProgress {
            kind,
            provider_id,
            operation_id,
            progress,
            step,
        }))
    }
}

/// One recorded change, stamped with the revision the tracker assigned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservedDelta {
    /// An instance was created or its observed record changed.
    InstanceUpserted {
        /// The revision this delta produced.
        revision: u64,
        /// The new instance record.
        instance: ObservedInstance,
    },
    /// An instance no longer exists on the node.
    InstanceRemoved {
        /// The revision this delta produced.
        revision: u64,
        /// The removed provider id.
        provider_id: String,
        /// The removed instance kind.
        kind: InstanceKind,
    },
    /// The node's overall health changed.
    HealthChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new health.
        health: NodeHealth,
    },
    /// The node's software versions changed.
    SoftwareVersionsChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The full version map.
        software_versions: BTreeMap<String, String>,
    },
    /// The node's capabilities changed.
    CapabilitiesChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new capability snapshot.
        capabilities: CapabilitySnapshot,
    },
    /// The data-root health records changed.
    DataRootsChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The current data-root records.
        data_roots: Vec<ObservedDataRoot>,
    },
    /// The firewall enforcement status changed.
    FirewallChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new enforcement status.
        firewall: FirewallEnforcement,
    },
    /// The applied configuration changed.
    AppliedConfigChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The applied configuration, when one exists.
        applied_config: Option<AppliedConfigState>,
    },
    /// An operation reported progress on one instance.
    OperationProgress {
        /// The revision this delta produced.
        revision: u64,
        /// The instance kind.
        kind: InstanceKind,
        /// The instance provider id.
        provider_id: String,
        /// The operation id.
        operation_id: String,
        /// The operation's progress percentage, when known.
        progress: Option<u8>,
        /// The operation's current step, when known.
        step: Option<String>,
    },
}

impl ObservedDelta {
    /// The revision this delta produced.
    #[must_use]
    pub fn revision(&self) -> u64 {
        match self {
            Self::InstanceUpserted { revision, .. }
            | Self::InstanceRemoved { revision, .. }
            | Self::HealthChanged { revision, .. }
            | Self::SoftwareVersionsChanged { revision, .. }
            | Self::CapabilitiesChanged { revision, .. }
            | Self::DataRootsChanged { revision, .. }
            | Self::FirewallChanged { revision, .. }
            | Self::AppliedConfigChanged { revision, .. }
            | Self::OperationProgress { revision, .. } => *revision,
        }
    }
}

/// Why a subscriber cannot resume from its acknowledged revision and needs a
/// fresh snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResyncRequired {
    /// The request names a different boot id than the node's current one.
    #[error("the node reported a different boot id")]
    BootIdMismatch,
    /// The acknowledged revision is older than the replay journal.
    #[error("the acknowledged revision is older than the replay journal")]
    JournalGap,
    /// The acknowledged revision is ahead of the node's revision.
    #[error("the acknowledged revision is ahead of the node revision")]
    FutureRevision,
}

/// The node's observed state, revision, replay journal, and subscriber fan-out.
#[derive(Clone)]
pub struct ObservedStateTracker {
    inner: Arc<TrackerInner>,
}

struct TrackerInner {
    boot_id: BootId,
    state: RwLock<TrackerState>,
    updates: broadcast::Sender<ObservedDelta>,
}

struct TrackerState {
    snapshot: ObservedState,
    journal: VecDeque<ObservedDelta>,
    journal_capacity: usize,
    acked_revision: Option<u64>,
    resync_interval: Duration,
    last_resync: Option<Timestamp>,
}

impl ObservedStateTracker {
    /// Build a tracker over the initial snapshot at revision zero.
    ///
    /// `boot_id` is authoritative: the initial snapshot is stamped with it.
    #[must_use]
    pub fn new(boot_id: BootId, mut initial: ObservedState) -> Self {
        initial.boot_id.clone_from(&boot_id);
        let (updates, _) = broadcast::channel(DEFAULT_JOURNAL_CAPACITY);
        Self {
            inner: Arc::new(TrackerInner {
                boot_id,
                state: RwLock::new(TrackerState {
                    snapshot: initial,
                    journal: VecDeque::new(),
                    journal_capacity: DEFAULT_JOURNAL_CAPACITY,
                    acked_revision: None,
                    resync_interval: DEFAULT_RESYNC_INTERVAL,
                    last_resync: None,
                }),
                updates,
            }),
        }
    }

    /// Bound the replay journal and the subscriber buffer to `capacity`
    /// deltas. Call before sharing the tracker.
    #[must_use]
    pub fn with_journal_capacity(self, capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let (snapshot, journal, acked_revision, resync_interval, last_resync) = {
            let state = self.read_state();
            (
                state.snapshot.clone(),
                state.journal.clone(),
                state.acked_revision,
                state.resync_interval,
                state.last_resync,
            )
        };
        let skip = journal.len().saturating_sub(capacity);
        let (updates, _) = broadcast::channel(capacity);
        Self {
            inner: Arc::new(TrackerInner {
                boot_id: self.inner.boot_id.clone(),
                state: RwLock::new(TrackerState {
                    snapshot,
                    journal: journal.into_iter().skip(skip).collect(),
                    journal_capacity: capacity,
                    acked_revision,
                    resync_interval,
                    last_resync,
                }),
                updates,
            }),
        }
    }

    /// Configure how often a periodic full snapshot is due.
    #[must_use]
    pub fn with_resync_interval(self, interval: Duration) -> Self {
        let interval = if interval.is_zero() {
            DEFAULT_RESYNC_INTERVAL
        } else {
            interval
        };
        self.write_state().resync_interval = interval;
        self
    }

    /// The boot id this tracker belongs to.
    #[must_use]
    pub fn boot_id(&self) -> &BootId {
        &self.inner.boot_id
    }

    /// The current full snapshot.
    #[must_use]
    pub fn snapshot(&self) -> ObservedState {
        self.read_state().snapshot.clone()
    }

    /// The current revision.
    #[must_use]
    pub fn current_revision(&self) -> u64 {
        self.read_state().snapshot.revision
    }

    /// Apply `change` at `now`, assign the next revision, journal the delta,
    /// and notify subscribers.
    #[expect(
        clippy::must_use_candidate,
        reason = "callers that only drive the tracker do not need the emitted delta"
    )]
    pub fn record(&self, change: ObservedChange, now: Timestamp) -> ObservedDelta {
        let mut state = self.write_state();
        let revision = state.snapshot.revision + 1;
        let delta = match change.0 {
            Change::InstanceUpserted(instance) => {
                upsert_instance(&mut state.snapshot.instances, instance.clone());
                ObservedDelta::InstanceUpserted { revision, instance }
            }
            Change::InstanceRemoved { provider_id, kind } => {
                state
                    .snapshot
                    .instances
                    .retain(|record| !(record.kind == kind && record.provider_id == provider_id));
                ObservedDelta::InstanceRemoved {
                    revision,
                    provider_id,
                    kind,
                }
            }
            Change::HealthChanged(health) => {
                state.snapshot.health.clone_from(&health);
                ObservedDelta::HealthChanged { revision, health }
            }
            Change::SoftwareVersionsChanged(software_versions) => {
                state
                    .snapshot
                    .software_versions
                    .clone_from(&software_versions);
                ObservedDelta::SoftwareVersionsChanged {
                    revision,
                    software_versions,
                }
            }
            Change::CapabilitiesChanged(capabilities) => {
                state.snapshot.capabilities.clone_from(&capabilities);
                ObservedDelta::CapabilitiesChanged {
                    revision,
                    capabilities,
                }
            }
            Change::DataRootsChanged(data_roots) => {
                state.snapshot.data_roots.clone_from(&data_roots);
                ObservedDelta::DataRootsChanged {
                    revision,
                    data_roots,
                }
            }
            Change::FirewallChanged(firewall) => {
                state.snapshot.firewall.clone_from(&firewall);
                ObservedDelta::FirewallChanged { revision, firewall }
            }
            Change::AppliedConfigChanged(applied_config) => {
                state.snapshot.applied_config.clone_from(&applied_config);
                ObservedDelta::AppliedConfigChanged {
                    revision,
                    applied_config,
                }
            }
            Change::OperationProgress {
                kind,
                provider_id,
                operation_id,
                progress,
                step,
            } => {
                if let Some(record) = state
                    .snapshot
                    .instances
                    .iter_mut()
                    .find(|record| record.kind == kind && record.provider_id == provider_id)
                {
                    record.operation_id = Some(operation_id.clone());
                    record.progress = progress;
                    record.step.clone_from(&step);
                    record.updated_at = now;
                }
                ObservedDelta::OperationProgress {
                    revision,
                    kind,
                    provider_id,
                    operation_id,
                    progress,
                    step,
                }
            }
        };
        state.snapshot.revision = revision;
        state.journal.push_back(delta.clone());
        while state.journal.len() > state.journal_capacity {
            state.journal.pop_front();
        }
        let _ = self.inner.updates.send(delta.clone());
        delta
    }

    /// The deltas after `acked_revision` when the journal still holds them.
    ///
    /// # Errors
    ///
    /// Returns [`ResyncRequired`] when `boot_id` is not the current boot, the
    /// acknowledged revision is ahead of the node, or the journal no longer
    /// reaches back to the first unacknowledged delta.
    pub fn deltas_since(
        &self,
        boot_id: &BootId,
        acked_revision: u64,
    ) -> Result<Vec<ObservedDelta>, ResyncRequired> {
        if boot_id != &self.inner.boot_id {
            return Err(ResyncRequired::BootIdMismatch);
        }
        let state = self.read_state();
        let current = state.snapshot.revision;
        if acked_revision > current {
            return Err(ResyncRequired::FutureRevision);
        }
        if acked_revision == current {
            return Ok(Vec::new());
        }
        let journal_start = state
            .journal
            .front()
            .map_or(current + 1, ObservedDelta::revision);
        if acked_revision + 1 < journal_start {
            return Err(ResyncRequired::JournalGap);
        }
        Ok(state
            .journal
            .iter()
            .filter(|delta| delta.revision() > acked_revision)
            .cloned()
            .collect())
    }

    /// Record the panel's acknowledgement of `revision`.
    ///
    /// Returns `true` when the acknowledgement was accepted. A foreign boot id,
    /// a future revision, or a revision not newer than the recorded one is
    /// ignored.
    #[must_use]
    pub fn acknowledge(&self, boot_id: &BootId, revision: u64) -> bool {
        if boot_id != &self.inner.boot_id {
            return false;
        }
        let mut state = self.write_state();
        if revision > state.snapshot.revision {
            return false;
        }
        if state.acked_revision.is_some_and(|acked| revision <= acked) {
            return false;
        }
        state.acked_revision = Some(revision);
        true
    }

    /// The highest revision the panel acknowledged, if any.
    #[must_use]
    pub fn acked_revision(&self) -> Option<u64> {
        self.read_state().acked_revision
    }

    /// Subscribe to every delta recorded from now on.
    ///
    /// The channel is bounded; a subscriber that falls behind receives
    /// [`tokio::sync::broadcast::error::RecvError::Lagged`] and must resync
    /// from [`Self::snapshot`].
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<ObservedDelta> {
        self.inner.updates.subscribe()
    }

    /// Whether a periodic full snapshot is due at `now`.
    ///
    /// Never due before [`Self::resync_sent`] records the first snapshot.
    #[must_use]
    pub fn resync_due(&self, now: Timestamp) -> bool {
        let state = self.read_state();
        let Some(last) = state.last_resync else {
            return false;
        };
        let interval_ms = i64::try_from(state.resync_interval.as_millis()).unwrap_or(i64::MAX);
        now.as_millisecond().saturating_sub(last.as_millisecond()) >= interval_ms
    }

    /// Record that a full snapshot was sent at `now`.
    pub fn resync_sent(&self, now: Timestamp) {
        self.write_state().last_resync = Some(now);
    }

    fn read_state(&self) -> RwLockReadGuard<'_, TrackerState> {
        self.inner
            .state
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn write_state(&self) -> RwLockWriteGuard<'_, TrackerState> {
        self.inner
            .state
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn upsert_instance(instances: &mut Vec<ObservedInstance>, instance: ObservedInstance) {
    if let Some(existing) = instances
        .iter_mut()
        .find(|record| record.kind == instance.kind && record.provider_id == instance.provider_id)
    {
        *existing = instance;
    } else {
        instances.push(instance);
    }
}

fn validate_unique_roots(data_roots: &[ObservedDataRoot]) -> Result<(), DomainError> {
    let mut names = BTreeSet::new();
    for root in data_roots {
        if !names.insert(root.name.as_str()) {
            return Err(DomainError::validation(
                "data_roots",
                format!("duplicate data root `{}`", root.name),
            ));
        }
    }
    Ok(())
}

fn validate_unique_instances(instances: &[ObservedInstance]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for record in instances {
        if !seen.insert((record.kind, record.provider_id.as_str())) {
            return Err(DomainError::validation(
                "instances",
                format!(
                    "duplicate instance `{}` for kind {}",
                    record.provider_id, record.kind
                ),
            ));
        }
    }
    Ok(())
}

fn require_text(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::validation(
            field,
            format!("`{field}` must not be blank"),
        ));
    }
    if secret::contains_secret_value(value) {
        return Err(DomainError::validation(
            field,
            format!("`{field}` must not contain a secret value"),
        ));
    }
    Ok(())
}

fn validate_progress(progress: Option<u8>) -> Result<(), DomainError> {
    if let Some(progress) = progress
        && progress > 100
    {
        return Err(DomainError::validation(
            "progress",
            "progress must be at most 100",
        ));
    }
    Ok(())
}

/// Rejects a firewall reason that looks like a secret.
fn validate_firewall_value(firewall: &FirewallEnforcement) -> Result<(), DomainError> {
    if let Some(reason) = firewall.reason() {
        require_text("reason", reason)?;
    }
    Ok(())
}

/// Rejects a secret-looking firewall reason in the observed state.
fn validate_firewall_state(firewall: &FirewallEnforcement) -> Result<(), DomainError> {
    if let Some(reason) = firewall.reason() {
        require_text("firewall", reason)?;
    }
    Ok(())
}

/// Rejects secret-looking software-version keys and values.
fn validate_software_versions(versions: &BTreeMap<String, String>) -> Result<(), DomainError> {
    for (key, value) in versions {
        require_text("software_versions", key)?;
        require_text("software_versions", value)?;
    }
    Ok(())
}

/// Rejects secret-looking capability unavailability reasons.
fn validate_capabilities(capabilities: &CapabilitySnapshot) -> Result<(), DomainError> {
    for (_, state) in capabilities.iter() {
        if let Some(reason) = state.reason() {
            require_text("capabilities", reason)?;
        }
    }
    Ok(())
}

/// Replaces a secret-looking health reason so it never reaches the state.
fn sanitize_health(health: NodeHealth) -> NodeHealth {
    match health {
        NodeHealth::Degraded { reason } => NodeHealth::Degraded {
            reason: redact_reason(reason),
        },
        NodeHealth::Unhealthy { reason } => NodeHealth::Unhealthy {
            reason: redact_reason(reason),
        },
        NodeHealth::Healthy => NodeHealth::Healthy,
    }
}

/// Replaces a secret-looking firewall reason so it never reaches the state.
fn sanitize_firewall(firewall: FirewallEnforcement) -> FirewallEnforcement {
    match firewall {
        FirewallEnforcement::Unavailable { reason } => FirewallEnforcement::Unavailable {
            reason: redact_reason(reason),
        },
        FirewallEnforcement::Enforced => FirewallEnforcement::Enforced,
    }
}

/// Drops software-version entries whose key or value looks like a secret.
fn sanitize_software_versions(versions: BTreeMap<String, String>) -> BTreeMap<String, String> {
    versions
        .into_iter()
        .filter(|(key, value)| {
            !secret::contains_secret_value(key) && !secret::contains_secret_value(value)
        })
        .collect()
}

/// Replaces secret-looking capability reasons in a snapshot.
fn sanitize_capabilities(capabilities: &CapabilitySnapshot) -> CapabilitySnapshot {
    let entries = capabilities
        .iter()
        .map(|(key, state)| {
            let state = match state {
                crate::capabilities::CapabilityState::Unavailable { reason }
                    if secret::contains_secret_value(reason) =>
                {
                    crate::capabilities::CapabilityState::Unavailable {
                        reason: REDACTED_REASON.to_owned(),
                    }
                }
                other => other.clone(),
            };
            (*key, state)
        })
        .collect();
    CapabilitySnapshot::from_entries(entries)
}

/// Reason text recorded in place of a value that looked like a secret.
const REDACTED_REASON: &str = "reason withheld because it contained a secret value";

/// Returns `reason`, or the withheld text when it looks like a secret.
fn redact_reason(reason: String) -> String {
    if secret::contains_secret_value(&reason) {
        REDACTED_REASON.to_owned()
    } else {
        reason
    }
}

#[cfg(test)]
mod tests;
