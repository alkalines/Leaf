//! The panel-side model of the state a node's agent observes.
//!
//! The node owns observed facts; the panel stores the latest snapshot with the
//! time it was observed and derives liveness from its age. These types are the
//! validated panel representation, independent of the wire protocol and of the
//! panel's own server business rules.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::gateway::{CapabilityState, InstanceKind, NodeCapabilities};

/// The observed lifecycle of one instance, separate from panel server status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
        Self::all()
            .into_iter()
            .find(|lifecycle| lifecycle.as_str() == text)
            .ok_or_else(|| {
                DomainError::validation("lifecycle", format!("unknown observed lifecycle `{text}`"))
            })
    }
}

/// The overall health a node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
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
    /// Build a degraded health state, refusing a blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `reason` is empty or whitespace.
    pub fn degraded(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        require_text("reason", &reason)?;
        Ok(Self::Degraded { reason })
    }

    /// Build an unhealthy health state, refusing a blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `reason` is empty or whitespace.
    pub fn unhealthy(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        require_text("reason", &reason)?;
        Ok(Self::Unhealthy { reason })
    }

    /// Why the node is degraded or unhealthy, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Healthy => None,
            Self::Degraded { reason } | Self::Unhealthy { reason } => Some(reason),
        }
    }

    /// Whether the node reported itself healthy.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        matches!(self, Self::Healthy)
    }

    fn validate(&self) -> Result<(), DomainError> {
        if let Some(reason) = self.reason() {
            require_text("health", reason)?;
        }
        Ok(())
    }
}

/// The health of one configured data root on the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedDataRoot {
    name: String,
    available: bool,
    writable: bool,
    capacity_bytes: u64,
    free_bytes: u64,
    #[serde(default)]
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
        let root = Self {
            name: name.into(),
            available,
            writable,
            capacity_bytes,
            free_bytes,
            reason,
        };
        root.validate()?;
        Ok(root)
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

    fn validate(&self) -> Result<(), DomainError> {
        require_text("name", &self.name)?;
        if self.free_bytes > self.capacity_bytes {
            return Err(DomainError::validation(
                "free_bytes",
                "free space exceeds capacity",
            ));
        }
        if self.available && !self.writable {
            return Err(DomainError::validation(
                "writable",
                "an available root must be writable",
            ));
        }
        if let Some(reason) = &self.reason {
            require_text("reason", reason)?;
        }
        if !self.available && self.reason.is_none() {
            return Err(DomainError::validation(
                "reason",
                "an unavailable root requires a reason",
            ));
        }
        Ok(())
    }
}

/// The firewall enforcement status a node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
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
    /// Build an unavailable firewall state, refusing a blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `reason` is empty or whitespace.
    pub fn unavailable(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        require_text("reason", &reason)?;
        Ok(Self::Unavailable { reason })
    }

    /// Why enforcement is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Enforced => None,
            Self::Unavailable { reason } => Some(reason),
        }
    }

    /// Whether the firewall enforces the current policy.
    #[must_use]
    pub fn is_enforced(&self) -> bool {
        matches!(self, Self::Enforced)
    }

    fn validate(&self) -> Result<(), DomainError> {
        if let Some(reason) = self.reason() {
            require_text("firewall", reason)?;
        }
        Ok(())
    }
}

/// The status of the node's applied configuration revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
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
    /// The stable `snake_case` name used in storage and reports.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Degraded { .. } => "degraded",
            Self::Failed { .. } => "failed",
            Self::RestartRequired { .. } => "restart_required",
        }
    }

    /// The reason carried by a non-success status, when it has one.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Applied => None,
            Self::Degraded { reason }
            | Self::Failed { reason }
            | Self::RestartRequired { reason } => Some(reason),
        }
    }

    fn validate(&self) -> Result<(), DomainError> {
        if let Some(reason) = self.reason() {
            require_text("applied_config", reason)?;
        }
        Ok(())
    }
}

/// The configuration revision a node reports as applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedAppliedConfig {
    revision: u64,
    digest: String,
    status: AppliedConfigStatus,
}

impl ObservedAppliedConfig {
    /// Build an applied-configuration record after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the digest or a status reason is
    /// blank.
    pub fn new(
        revision: u64,
        digest: impl Into<String>,
        status: AppliedConfigStatus,
    ) -> Result<Self, DomainError> {
        let digest = digest.into();
        require_text("digest", &digest)?;
        status.validate()?;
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

    fn validate(&self) -> Result<(), DomainError> {
        require_text("digest", &self.digest)?;
        self.status.validate()
    }
}

/// One instance as the node observes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedInstance {
    provider_id: String,
    kind: InstanceKind,
    lifecycle: ObservedLifecycle,
    #[serde(default)]
    operation_id: Option<String>,
    #[serde(default)]
    progress: Option<u8>,
    #[serde(default)]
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

    /// The in-flight operation id, when known.
    #[must_use]
    pub fn operation_id(&self) -> Option<&str> {
        self.operation_id.as_deref()
    }

    /// The operation progress percentage, when known.
    #[must_use]
    pub fn progress(&self) -> Option<u8> {
        self.progress
    }

    /// The operation step, when known.
    #[must_use]
    pub fn step(&self) -> Option<&str> {
        self.step.as_deref()
    }

    /// When the observed record last changed.
    #[must_use]
    pub fn updated_at(&self) -> Timestamp {
        self.updated_at
    }

    fn validate(&self) -> Result<(), DomainError> {
        require_text("provider_id", &self.provider_id)?;
        if let Some(operation_id) = &self.operation_id {
            require_text("operation_id", operation_id)?;
        }
        if let Some(step) = &self.step {
            require_text("step", step)?;
        }
        validate_progress(self.progress)
    }
}

/// The latest full state a node's agent observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "NodeObservedStateRepr")]
pub struct NodeObservedState {
    boot_id: String,
    revision: u64,
    observed_at: Timestamp,
    health: NodeHealth,
    software_versions: BTreeMap<String, String>,
    capabilities: NodeCapabilities,
    data_roots: Vec<ObservedDataRoot>,
    firewall: FirewallEnforcement,
    applied_config: Option<ObservedAppliedConfig>,
    instances: Vec<ObservedInstance>,
}

/// The unvalidated shape serde reads before [`NodeObservedState::new`] checks
/// its invariants.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeObservedStateRepr {
    boot_id: String,
    revision: u64,
    observed_at: Timestamp,
    health: NodeHealth,
    software_versions: BTreeMap<String, String>,
    capabilities: NodeCapabilities,
    data_roots: Vec<ObservedDataRoot>,
    firewall: FirewallEnforcement,
    #[serde(default)]
    applied_config: Option<ObservedAppliedConfig>,
    instances: Vec<ObservedInstance>,
}

impl TryFrom<NodeObservedStateRepr> for NodeObservedState {
    type Error = DomainError;

    fn try_from(repr: NodeObservedStateRepr) -> Result<Self, Self::Error> {
        Self::new(
            repr.boot_id,
            repr.revision,
            repr.observed_at,
            repr.health,
            repr.software_versions,
            repr.capabilities,
            repr.data_roots,
            repr.firewall,
            repr.applied_config,
            repr.instances,
        )
    }
}

impl NodeObservedState {
    /// Build a full observed-state snapshot after validating every field.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the boot id, a software version
    /// entry, a capability reason, a data root, a firewall reason, the applied
    /// configuration, or an instance record is invalid.
    #[expect(
        clippy::too_many_arguments,
        reason = "an observed snapshot carries every field the node reports"
    )]
    pub fn new(
        boot_id: impl Into<String>,
        revision: u64,
        observed_at: Timestamp,
        health: NodeHealth,
        software_versions: BTreeMap<String, String>,
        capabilities: NodeCapabilities,
        data_roots: Vec<ObservedDataRoot>,
        firewall: FirewallEnforcement,
        applied_config: Option<ObservedAppliedConfig>,
        instances: Vec<ObservedInstance>,
    ) -> Result<Self, DomainError> {
        let boot_id = boot_id.into();
        require_text("boot_id", &boot_id)?;
        health.validate()?;
        for (name, version) in &software_versions {
            require_text("software_versions", name)?;
            require_text("software_versions", version)?;
        }
        for (_, state) in capabilities.iter() {
            if let CapabilityState::Unavailable { reason } = state {
                require_text("reason", reason)?;
            }
        }
        for root in &data_roots {
            root.validate()?;
        }
        firewall.validate()?;
        if let Some(config) = &applied_config {
            config.validate()?;
        }
        for instance in &instances {
            instance.validate()?;
        }
        Ok(Self {
            boot_id,
            revision,
            observed_at,
            health,
            software_versions,
            capabilities,
            data_roots,
            firewall,
            applied_config,
            instances,
        })
    }

    /// The node boot the snapshot belongs to.
    #[must_use]
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// The node's monotonic state revision.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// When the panel observed this snapshot.
    #[must_use]
    pub fn observed_at(&self) -> Timestamp {
        self.observed_at
    }

    /// The node's health.
    #[must_use]
    pub fn health(&self) -> &NodeHealth {
        &self.health
    }

    /// The software versions reported by the node.
    #[must_use]
    pub fn software_versions(&self) -> &BTreeMap<String, String> {
        &self.software_versions
    }

    /// The node's capability snapshot.
    #[must_use]
    pub fn capabilities(&self) -> &NodeCapabilities {
        &self.capabilities
    }

    /// The health of each configured data root.
    #[must_use]
    pub fn data_roots(&self) -> &[ObservedDataRoot] {
        &self.data_roots
    }

    /// The firewall enforcement status.
    #[must_use]
    pub fn firewall(&self) -> &FirewallEnforcement {
        &self.firewall
    }

    /// The applied configuration, when one exists.
    #[must_use]
    pub fn applied_config(&self) -> Option<&ObservedAppliedConfig> {
        self.applied_config.as_ref()
    }

    /// The observed instance records.
    #[must_use]
    pub fn instances(&self) -> &[ObservedInstance] {
        &self.instances
    }

    /// Replace the capability snapshot, keeping the rest of the observation.
    pub fn set_capabilities(&mut self, capabilities: NodeCapabilities) {
        self.capabilities = capabilities;
    }
}

/// Reject a blank text field.
fn require_text(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::validation(field, "must not be blank"));
    }
    Ok(())
}

/// Reject progress above 100 percent.
fn validate_progress(progress: Option<u8>) -> Result<(), DomainError> {
    if progress.is_some_and(|progress| progress > 100) {
        return Err(DomainError::validation("progress", "must be at most 100"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use serde_json::json;

    use super::*;
    use crate::gateway::{CapabilityOperation, CapabilityScope};

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a valid instant")
    }

    fn healthy_state() -> NodeObservedState {
        NodeObservedState::new(
            "boot-1",
            7,
            at("2026-12-15T10:00:00Z"),
            NodeHealth::Healthy,
            BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
            NodeCapabilities::default(),
            Vec::new(),
            FirewallEnforcement::Enforced,
            None,
            Vec::new(),
        )
        .expect("a valid snapshot")
    }

    #[test]
    fn observed_lifecycles_round_trip_through_their_names() {
        for lifecycle in ObservedLifecycle::all() {
            assert_eq!(
                ObservedLifecycle::from_str(lifecycle.as_str()).expect("a known lifecycle"),
                lifecycle
            );
        }
    }

    #[test]
    fn unknown_observed_lifecycle_is_rejected() {
        let error = ObservedLifecycle::from_str("exploding").expect_err("not a lifecycle");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "lifecycle"),
            "{error}"
        );
    }

    #[test]
    fn observed_state_rejects_a_blank_boot_id() {
        let error = NodeObservedState::new(
            "  ",
            1,
            at("2026-12-15T10:00:00Z"),
            NodeHealth::Healthy,
            BTreeMap::new(),
            NodeCapabilities::default(),
            Vec::new(),
            FirewallEnforcement::Enforced,
            None,
            Vec::new(),
        )
        .expect_err("a boot id is required");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "boot_id"),
            "{error}"
        );
    }

    #[test]
    fn health_and_firewall_refuse_a_blank_reason() {
        assert!(NodeHealth::degraded("  ").is_err());
        assert!(NodeHealth::unhealthy("").is_err());
        assert!(FirewallEnforcement::unavailable(" ").is_err());
    }

    #[test]
    fn observed_state_rejects_a_blank_health_reason_through_serde() {
        let value = json!({
            "boot_id": "boot-1",
            "revision": 1,
            "observed_at": "2026-12-15T10:00:00Z",
            "health": {"state": "degraded", "reason": " "},
            "software_versions": {},
            "capabilities": [],
            "data_roots": [],
            "firewall": {"state": "enforced"},
            "instances": [],
        });

        let error = serde_json::from_value::<NodeObservedState>(value)
            .expect_err("a degraded node needs a reason");

        assert!(
            matches!(error.classify(), serde_json::error::Category::Data),
            "{error}"
        );
    }

    #[test]
    fn observed_state_rejects_a_capability_without_a_reason_through_serde() {
        let value = json!({
            "boot_id": "boot-1",
            "revision": 1,
            "observed_at": "2026-12-15T10:00:00Z",
            "health": {"state": "healthy"},
            "software_versions": {},
            "capabilities": [{
                "scope": "node",
                "operation": "firewall",
                "state": {"unavailable": {"reason": " "}},
            }],
            "data_roots": [],
            "firewall": {"state": "enforced"},
            "instances": [],
        });

        assert!(
            serde_json::from_value::<NodeObservedState>(value).is_err(),
            "a blank capability reason is refused"
        );
    }

    #[test]
    fn observed_state_round_trips_through_json() {
        let capabilities = NodeCapabilities::from_entries(BTreeMap::from([
            (
                (CapabilityScope::Node, CapabilityOperation::SystemInfo),
                CapabilityState::Ready,
            ),
            (
                (CapabilityScope::Node, CapabilityOperation::Firewall),
                CapabilityState::unavailable("nft is absent").expect("a reason"),
            ),
            (
                (
                    CapabilityScope::Instance(InstanceKind::Vm),
                    CapabilityOperation::InstanceCreate,
                ),
                CapabilityState::Unsupported,
            ),
        ]))
        .expect("a valid snapshot");
        let state = NodeObservedState::new(
            "boot-1",
            3,
            at("2026-12-15T10:00:00Z"),
            NodeHealth::degraded("one provider is down").expect("a reason"),
            BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
            capabilities,
            vec![
                ObservedDataRoot::new("volumes", true, true, 1_000, 400, None)
                    .expect("a valid root"),
            ],
            FirewallEnforcement::unavailable("nft is absent").expect("a reason"),
            Some(
                ObservedAppliedConfig::new(
                    2,
                    "abc123",
                    AppliedConfigStatus::Degraded {
                        reason: "one subsystem rolled back".to_owned(),
                    },
                )
                .expect("a valid applied config"),
            ),
            vec![
                ObservedInstance::new(
                    "vm-1",
                    InstanceKind::Vm,
                    ObservedLifecycle::Running,
                    at("2026-12-15T09:59:00Z"),
                )
                .expect("a valid instance"),
            ],
        )
        .expect("a valid snapshot");

        let encoded = serde_json::to_value(&state).expect("serializes");
        let decoded = serde_json::from_value::<NodeObservedState>(encoded).expect("deserializes");

        assert_eq!(decoded, state);
    }

    #[test]
    fn data_root_rejects_inconsistent_health() {
        assert!(
            ObservedDataRoot::new("volumes", true, false, 100, 10, None).is_err(),
            "an available root must be writable"
        );
        assert!(
            ObservedDataRoot::new("volumes", false, false, 100, 10, None).is_err(),
            "an unavailable root needs a reason"
        );
        assert!(
            ObservedDataRoot::new("volumes", true, true, 100, 200, None).is_err(),
            "free space cannot exceed capacity"
        );
    }

    #[test]
    fn applied_config_rejects_a_blank_digest() {
        let error = ObservedAppliedConfig::new(1, " ", AppliedConfigStatus::Applied)
            .expect_err("a digest is required");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "digest"),
            "{error}"
        );
    }

    #[test]
    fn observed_instance_rejects_blank_ids_and_progress_over_100() {
        let at = at("2026-12-15T10:00:00Z");
        assert!(
            ObservedInstance::new(" ", InstanceKind::Vm, ObservedLifecycle::Running, at).is_err()
        );

        let instance =
            ObservedInstance::new("vm-1", InstanceKind::Vm, ObservedLifecycle::Running, at)
                .expect("a valid instance");
        assert!(instance.clone().with_operation(" ", None, None).is_err());
        assert!(
            instance
                .clone()
                .with_operation("op-1", Some(101), None)
                .is_err()
        );
        assert!(
            instance
                .clone()
                .with_operation("op-1", Some(50), Some(" "))
                .is_err()
        );

        let with_operation = instance
            .with_operation("op-1", Some(50), Some("copying"))
            .expect("a valid operation");
        assert_eq!(with_operation.operation_id(), Some("op-1"));
        assert_eq!(with_operation.progress(), Some(50));
        assert_eq!(with_operation.step(), Some("copying"));
    }

    #[test]
    fn healthy_state_reads_back_every_field() {
        let state = healthy_state();

        assert_eq!(state.boot_id(), "boot-1");
        assert_eq!(state.revision(), 7);
        assert_eq!(state.observed_at(), at("2026-12-15T10:00:00Z"));
        assert!(state.health().is_healthy());
        assert_eq!(
            state.software_versions().get("agent").map(String::as_str),
            Some("0.1.0")
        );
        assert!(state.capabilities().is_empty());
        assert!(state.firewall().is_enforced());
        assert!(state.applied_config().is_none());
    }
}
