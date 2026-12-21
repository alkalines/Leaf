//! Typed payloads for the node observed-state stream.
//!
//! The node sends a full [`StateSnapshotPayload`] and ordered
//! [`StateDeltaPayload`] messages carrying a boot id and monotonic revision.
//! The panel acknowledges the revision it persisted with
//! [`StateAckPayload`], asks for a full snapshot outside the stream with
//! [`PullStateSnapshotPayload`], and starts or replaces a stream with
//! [`SubscribeObservedStatePayload`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;

mod secret;

/// The wire form of an instance kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKindDto {
    /// An Incus virtual machine.
    Vm,
    /// An Incus container.
    Container,
    /// A game server hosted by Wings.
    Game,
}

/// The wire form of the observed instance lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservedLifecycleDto {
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

/// The wire name of a capability readiness state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityStateKind {
    /// A handler exists and reports no obstacle.
    Ready,
    /// A handler exists but cannot run right now.
    Unavailable,
    /// No handler serves the operation.
    Unsupported,
}

/// One capability entry keyed by scope and operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEntryDto {
    #[serde(deserialize_with = "deserialize_text")]
    scope: String,
    #[serde(deserialize_with = "deserialize_text")]
    operation: String,
    state: CapabilityStateKind,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_text"
    )]
    reason: Option<String>,
}

impl CapabilityEntryDto {
    /// Build a capability entry.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when a field is blank.
    pub fn new(
        scope: impl Into<String>,
        operation: impl Into<String>,
        state: CapabilityStateKind,
        reason: Option<String>,
    ) -> Result<Self, ProtocolError> {
        let scope = scope.into();
        let operation = operation.into();
        require_text("scope", &scope)?;
        require_text("operation", &operation)?;
        if let Some(reason) = &reason {
            require_text("reason", reason)?;
        }
        Ok(Self {
            scope,
            operation,
            state,
            reason,
        })
    }

    /// The capability scope name.
    #[must_use]
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// The capability operation name.
    #[must_use]
    pub fn operation(&self) -> &str {
        &self.operation
    }

    /// The readiness state.
    #[must_use]
    pub fn state(&self) -> CapabilityStateKind {
        self.state
    }

    /// Why the operation is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// One observed instance record on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedInstanceDto {
    #[serde(deserialize_with = "deserialize_text")]
    provider_id: String,
    kind: InstanceKindDto,
    lifecycle: ObservedLifecycleDto,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_text"
    )]
    operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    progress: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_text"
    )]
    step: Option<String>,
    updated_at: String,
}

impl ObservedInstanceDto {
    /// Build an observed instance record.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when an identifier, step, or
    /// timestamp is blank or the progress exceeds 100.
    pub fn new(
        provider_id: impl Into<String>,
        kind: InstanceKindDto,
        lifecycle: ObservedLifecycleDto,
        operation_id: Option<String>,
        progress: Option<u8>,
        step: Option<String>,
        updated_at: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        let provider_id = provider_id.into();
        let updated_at = updated_at.into();
        require_text("provider_id", &provider_id)?;
        require_text("updated_at", &updated_at)?;
        if let Some(operation_id) = &operation_id {
            require_text("operation_id", operation_id)?;
        }
        if let Some(step) = &step {
            require_text("step", step)?;
        }
        if progress.is_some_and(|progress| progress > 100) {
            return Err(ProtocolError::Malformed(
                "progress must be at most 100".to_owned(),
            ));
        }
        Ok(Self {
            provider_id,
            kind,
            lifecycle,
            operation_id,
            progress,
            step,
            updated_at,
        })
    }

    /// The provider-assigned instance identifier.
    #[must_use]
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    /// The instance kind.
    #[must_use]
    pub fn kind(&self) -> InstanceKindDto {
        self.kind
    }

    /// The observed lifecycle.
    #[must_use]
    pub fn lifecycle(&self) -> ObservedLifecycleDto {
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

    /// The RFC 3339 timestamp of the last change.
    #[must_use]
    pub fn updated_at(&self) -> &str {
        &self.updated_at
    }
}

/// Health of one configured data root on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedDataRootDto {
    #[serde(deserialize_with = "deserialize_text")]
    name: String,
    available: bool,
    writable: bool,
    capacity_bytes: u64,
    free_bytes: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_text"
    )]
    reason: Option<String>,
}

impl ObservedDataRootDto {
    /// Build a data-root health record.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the name or reason is blank,
    /// free space exceeds capacity, an available root is not writable, or an
    /// unavailable root carries no reason.
    pub fn new(
        name: impl Into<String>,
        available: bool,
        writable: bool,
        capacity_bytes: u64,
        free_bytes: u64,
        reason: Option<String>,
    ) -> Result<Self, ProtocolError> {
        let name = name.into();
        require_text("name", &name)?;
        if free_bytes > capacity_bytes {
            return Err(ProtocolError::Malformed(
                "free space exceeds capacity".to_owned(),
            ));
        }
        if available && !writable {
            return Err(ProtocolError::Malformed(
                "an available root must be writable".to_owned(),
            ));
        }
        if let Some(reason) = &reason {
            require_text("reason", reason)?;
        }
        if !available && reason.is_none() {
            return Err(ProtocolError::Malformed(
                "an unavailable root requires a reason".to_owned(),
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

/// The wire form of the node health.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum NodeHealthDto {
    /// Every provider and subsystem is ready.
    Healthy,
    /// The node works with a degraded subsystem.
    Degraded {
        /// Why the node is degraded.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
    /// The node cannot serve its instances.
    Unhealthy {
        /// Why the node is unhealthy.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
}

/// The wire form of the firewall enforcement status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum FirewallEnforcementDto {
    /// The firewall executor enforces the current policy.
    Enforced,
    /// The firewall executor cannot enforce the policy.
    Unavailable {
        /// Why enforcement is unavailable.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
}

/// The wire form of the applied configuration status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppliedConfigStatusDto {
    /// Every subsystem applied.
    Applied,
    /// Some subsystems applied with a degradation.
    Degraded {
        /// Why the apply degraded.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
    /// The apply failed and the previous revision stayed active.
    Failed {
        /// Why the apply failed.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
    /// The revision applies only after a node restart.
    RestartRequired {
        /// Which field requires the restart.
        #[serde(deserialize_with = "deserialize_text")]
        reason: String,
    },
}

/// The wire form of the applied configuration revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppliedConfigDto {
    revision: u64,
    #[serde(deserialize_with = "deserialize_text")]
    digest: String,
    status: AppliedConfigStatusDto,
}

impl AppliedConfigDto {
    /// Build an applied-configuration record.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the digest is blank or a
    /// status reason is blank.
    pub fn new(
        revision: u64,
        digest: impl Into<String>,
        status: AppliedConfigStatusDto,
    ) -> Result<Self, ProtocolError> {
        let digest = digest.into();
        require_text("digest", &digest)?;
        let reason = match &status {
            AppliedConfigStatusDto::Applied => None,
            AppliedConfigStatusDto::Degraded { reason }
            | AppliedConfigStatusDto::Failed { reason }
            | AppliedConfigStatusDto::RestartRequired { reason } => Some(reason),
        };
        if let Some(reason) = reason {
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
    pub fn status(&self) -> &AppliedConfigStatusDto {
        &self.status
    }
}

/// The observed state fields carried inside a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservedStateDto {
    health: NodeHealthDto,
    #[serde(deserialize_with = "deserialize_text_map")]
    software_versions: BTreeMap<String, String>,
    capabilities: Vec<CapabilityEntryDto>,
    data_roots: Vec<ObservedDataRootDto>,
    firewall: FirewallEnforcementDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    applied_config: Option<AppliedConfigDto>,
    instances: Vec<ObservedInstanceDto>,
}

impl ObservedStateDto {
    /// Build the state body of a snapshot.
    #[must_use]
    pub fn new(
        health: NodeHealthDto,
        software_versions: BTreeMap<String, String>,
        capabilities: Vec<CapabilityEntryDto>,
        data_roots: Vec<ObservedDataRootDto>,
        firewall: FirewallEnforcementDto,
        applied_config: Option<AppliedConfigDto>,
        instances: Vec<ObservedInstanceDto>,
    ) -> Self {
        Self {
            health,
            software_versions,
            capabilities,
            data_roots,
            firewall,
            applied_config,
            instances,
        }
    }

    /// The node health.
    #[must_use]
    pub fn health(&self) -> &NodeHealthDto {
        &self.health
    }

    /// The software versions reported by the node.
    #[must_use]
    pub fn software_versions(&self) -> &BTreeMap<String, String> {
        &self.software_versions
    }

    /// The capability entries.
    #[must_use]
    pub fn capabilities(&self) -> &[CapabilityEntryDto] {
        &self.capabilities
    }

    /// The data-root health records.
    #[must_use]
    pub fn data_roots(&self) -> &[ObservedDataRootDto] {
        &self.data_roots
    }

    /// The firewall enforcement status.
    #[must_use]
    pub fn firewall(&self) -> &FirewallEnforcementDto {
        &self.firewall
    }

    /// The applied configuration, when one exists.
    #[must_use]
    pub fn applied_config(&self) -> Option<&AppliedConfigDto> {
        self.applied_config.as_ref()
    }

    /// The observed instance records.
    #[must_use]
    pub fn instances(&self) -> &[ObservedInstanceDto] {
        &self.instances
    }
}

/// One observed-state delta on the wire, stamped with its revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObservedDeltaDto {
    /// An instance was created or its observed record changed.
    InstanceUpserted {
        /// The revision this delta produced.
        revision: u64,
        /// The new instance record.
        instance: ObservedInstanceDto,
    },
    /// An instance no longer exists on the node.
    InstanceRemoved {
        /// The revision this delta produced.
        revision: u64,
        /// The removed provider id.
        #[serde(deserialize_with = "deserialize_text")]
        provider_id: String,
        /// The removed instance kind.
        kind: InstanceKindDto,
    },
    /// The node's overall health changed.
    HealthChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new health.
        health: NodeHealthDto,
    },
    /// The node's software versions changed.
    SoftwareVersionsChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The full version map.
        #[serde(deserialize_with = "deserialize_text_map")]
        software_versions: BTreeMap<String, String>,
    },
    /// The node's capabilities changed.
    CapabilitiesChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new capability entries.
        capabilities: Vec<CapabilityEntryDto>,
    },
    /// The data-root health records changed.
    DataRootsChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The current data-root records.
        data_roots: Vec<ObservedDataRootDto>,
    },
    /// The firewall enforcement status changed.
    FirewallChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The new enforcement status.
        firewall: FirewallEnforcementDto,
    },
    /// The applied configuration changed.
    AppliedConfigChanged {
        /// The revision this delta produced.
        revision: u64,
        /// The applied configuration, when one exists.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        applied_config: Option<AppliedConfigDto>,
    },
    /// An operation reported progress on one instance.
    OperationProgress {
        /// The revision this delta produced.
        revision: u64,
        /// The instance provider id.
        #[serde(deserialize_with = "deserialize_text")]
        provider_id: String,
        /// The instance kind.
        kind: InstanceKindDto,
        /// The operation id.
        #[serde(deserialize_with = "deserialize_text")]
        operation_id: String,
        /// The operation progress percentage, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<u8>,
        /// The operation step, when known.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_text"
        )]
        step: Option<String>,
    },
}

impl ObservedDeltaDto {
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

/// The panel's request to start or replace the observed-state stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscribeObservedStatePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    boot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    acked_revision: Option<u64>,
}

impl SubscribeObservedStatePayload {
    /// Build a subscription request.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the boot id is present but
    /// blank.
    pub fn new(boot_id: Option<&str>, acked_revision: Option<u64>) -> Result<Self, ProtocolError> {
        let boot_id = boot_id.map(str::to_owned);
        if let Some(boot_id) = &boot_id {
            require_text("boot_id", boot_id)?;
        }
        Ok(Self {
            boot_id,
            acked_revision,
        })
    }

    /// The boot id the panel last observed, when it has one.
    #[must_use]
    pub fn boot_id(&self) -> Option<&str> {
        self.boot_id.as_deref()
    }

    /// The revision the panel acknowledged, when it has one.
    #[must_use]
    pub fn acked_revision(&self) -> Option<u64> {
        self.acked_revision
    }
}

/// A full observed-state snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateSnapshotPayload {
    boot_id: String,
    revision: u64,
    state: ObservedStateDto,
}

impl StateSnapshotPayload {
    /// Build a full snapshot payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the boot id is blank.
    pub fn new(
        boot_id: impl Into<String>,
        revision: u64,
        state: ObservedStateDto,
    ) -> Result<Self, ProtocolError> {
        let boot_id = boot_id.into();
        require_text("boot_id", &boot_id)?;
        Ok(Self {
            boot_id,
            revision,
            state,
        })
    }

    /// The node's boot id.
    #[must_use]
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// The revision the snapshot was taken at.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The observed state fields.
    #[must_use]
    pub fn state(&self) -> &ObservedStateDto {
        &self.state
    }
}

/// One ordered delta from the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateDeltaPayload {
    boot_id: String,
    delta: ObservedDeltaDto,
}

impl StateDeltaPayload {
    /// Build a delta payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the boot id is blank.
    pub fn new(boot_id: impl Into<String>, delta: ObservedDeltaDto) -> Result<Self, ProtocolError> {
        let boot_id = boot_id.into();
        require_text("boot_id", &boot_id)?;
        Ok(Self { boot_id, delta })
    }

    /// The node's boot id.
    #[must_use]
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// The delta.
    #[must_use]
    pub fn delta(&self) -> &ObservedDeltaDto {
        &self.delta
    }
}

/// The panel's acknowledgement of a state revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateAckPayload {
    boot_id: String,
    revision: u64,
}

impl StateAckPayload {
    /// Build a state acknowledgement.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the boot id is blank.
    pub fn new(boot_id: impl Into<String>, revision: u64) -> Result<Self, ProtocolError> {
        let boot_id = boot_id.into();
        require_text("boot_id", &boot_id)?;
        Ok(Self { boot_id, revision })
    }

    /// The boot id being acknowledged.
    #[must_use]
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// The acknowledged revision.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// The panel's request for a full snapshot outside the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullStateSnapshotPayload {}

impl PullStateSnapshotPayload {
    /// Build the empty pull request.
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

/// Deserializes a text field, refusing secret-looking values.
fn deserialize_text<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    reject_secret(&value).map_err(serde::de::Error::custom)?;
    Ok(value)
}

/// Deserializes an optional text field, refusing secret-looking values.
fn deserialize_optional_text<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    if let Some(text) = &value {
        reject_secret(text).map_err(serde::de::Error::custom)?;
    }
    Ok(value)
}

/// Deserializes a software-version map, refusing secret-looking keys or values.
fn deserialize_text_map<'de, D>(deserializer: D) -> Result<BTreeMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let map = BTreeMap::<String, String>::deserialize(deserializer)?;
    for (key, value) in &map {
        reject_secret(key).map_err(serde::de::Error::custom)?;
        reject_secret(value).map_err(serde::de::Error::custom)?;
    }
    Ok(map)
}

/// Returns an error when `value` looks like a secret.
fn reject_secret(value: &str) -> Result<(), &'static str> {
    if secret::contains_secret_value(value) {
        Err("observed state must not contain a secret value")
    } else {
        Ok(())
    }
}
fn require_text(field: &'static str, value: &str) -> Result<(), ProtocolError> {
    if value.trim().is_empty() {
        return Err(ProtocolError::Malformed(format!(
            "`{field}` must not be blank"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;
    use crate::control::{ControlKind, ControlMessage};

    const BOOT: &str = "00000000-0000-4000-8000-000000000001";

    fn capability() -> CapabilityEntryDto {
        CapabilityEntryDto::new("node", "system_info", CapabilityStateKind::Ready, None)
            .expect("a valid capability")
    }

    fn root() -> ObservedDataRootDto {
        ObservedDataRootDto::new("volumes", true, true, 1_000, 400, None).expect("a valid root")
    }

    fn instance() -> ObservedInstanceDto {
        ObservedInstanceDto::new(
            "leaf-a",
            InstanceKindDto::Vm,
            ObservedLifecycleDto::Running,
            Some("op-1".to_owned()),
            Some(50),
            Some("starting".to_owned()),
            "2026-12-21T10:00:00Z",
        )
        .expect("a valid instance")
    }

    fn applied() -> AppliedConfigDto {
        AppliedConfigDto::new(3, "digest-3", AppliedConfigStatusDto::Applied)
            .expect("a valid applied config")
    }

    fn state() -> ObservedStateDto {
        ObservedStateDto::new(
            NodeHealthDto::Degraded {
                reason: "disk pressure".to_owned(),
            },
            BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
            vec![capability()],
            vec![root()],
            FirewallEnforcementDto::Unavailable {
                reason: "no nft".to_owned(),
            },
            Some(applied()),
            vec![instance()],
        )
    }

    fn round_trip(kind: ControlKind, payload: &impl serde::Serialize) -> ControlMessage {
        let message = ControlMessage::from_payload(kind, payload).expect("a control message");
        let encoded = message.encode().expect("encodes");
        ControlMessage::decode(&encoded).expect("decodes")
    }

    #[test]
    fn state_snapshot_payload_round_trips_inside_a_control_message() {
        let payload = StateSnapshotPayload::new(BOOT, 4, state()).expect("a valid snapshot");
        let decoded = round_trip(ControlKind::StateSnapshot, &payload);

        assert_eq!(decoded.kind(), ControlKind::StateSnapshot);
        let typed = decoded
            .payload_as::<StateSnapshotPayload>()
            .expect("typed snapshot");
        assert_eq!(typed, payload);
        assert_eq!(typed.boot_id(), BOOT);
        assert_eq!(typed.revision(), 4);
        assert_eq!(typed.state().instances(), &[instance()]);
    }

    #[test]
    fn state_delta_payload_round_trips_every_change_shape() {
        let deltas = vec![
            ObservedDeltaDto::InstanceUpserted {
                revision: 1,
                instance: instance(),
            },
            ObservedDeltaDto::InstanceRemoved {
                revision: 2,
                provider_id: "leaf-a".to_owned(),
                kind: InstanceKindDto::Vm,
            },
            ObservedDeltaDto::HealthChanged {
                revision: 3,
                health: NodeHealthDto::Unhealthy {
                    reason: "no providers".to_owned(),
                },
            },
            ObservedDeltaDto::SoftwareVersionsChanged {
                revision: 4,
                software_versions: BTreeMap::from([("agent".to_owned(), "0.2.0".to_owned())]),
            },
            ObservedDeltaDto::CapabilitiesChanged {
                revision: 5,
                capabilities: vec![capability()],
            },
            ObservedDeltaDto::DataRootsChanged {
                revision: 6,
                data_roots: vec![root()],
            },
            ObservedDeltaDto::FirewallChanged {
                revision: 7,
                firewall: FirewallEnforcementDto::Enforced,
            },
            ObservedDeltaDto::AppliedConfigChanged {
                revision: 8,
                applied_config: Some(applied()),
            },
            ObservedDeltaDto::OperationProgress {
                revision: 9,
                provider_id: "leaf-a".to_owned(),
                kind: InstanceKindDto::Vm,
                operation_id: "op-1".to_owned(),
                progress: Some(75),
                step: Some("installing".to_owned()),
            },
        ];

        for delta in deltas {
            let revision = delta.revision();
            let payload = StateDeltaPayload::new(BOOT, delta.clone()).expect("a valid delta");
            let decoded = round_trip(ControlKind::StateDelta, &payload);
            assert_eq!(decoded.kind(), ControlKind::StateDelta);
            let typed = decoded
                .payload_as::<StateDeltaPayload>()
                .expect("typed delta");
            assert_eq!(typed.boot_id(), BOOT);
            assert_eq!(typed.delta(), &delta);
            assert_eq!(typed.delta().revision(), revision);
        }
    }

    #[test]
    fn subscribe_payload_defaults_optional_fields_and_rejects_blank_boot_ids() {
        let message = ControlMessage::new(ControlKind::SubscribeObservedState, json!({}))
            .expect("an empty subscribe");
        let payload = message
            .payload_as::<SubscribeObservedStatePayload>()
            .expect("optional fields default");
        assert_eq!(payload.boot_id(), None);
        assert_eq!(payload.acked_revision(), None);

        let payload =
            SubscribeObservedStatePayload::new(Some(BOOT), Some(7)).expect("a valid subscribe");
        let decoded = round_trip(ControlKind::SubscribeObservedState, &payload);
        let typed = decoded
            .payload_as::<SubscribeObservedStatePayload>()
            .expect("typed subscribe");
        assert_eq!(typed.boot_id(), Some(BOOT));
        assert_eq!(typed.acked_revision(), Some(7));

        assert!(SubscribeObservedStatePayload::new(Some(" "), None).is_err());
    }

    #[test]
    fn state_ack_and_pull_snapshot_payloads_have_the_typed_shapes() {
        let ack = StateAckPayload::new(BOOT, 9).expect("a valid ack");
        let decoded = round_trip(ControlKind::StateAck, &ack);
        let typed = decoded.payload_as::<StateAckPayload>().expect("typed ack");
        assert_eq!(typed.boot_id(), BOOT);
        assert_eq!(typed.revision(), 9);

        let pull = PullStateSnapshotPayload::new();
        let message = ControlMessage::from_payload(ControlKind::PullStateSnapshot, &pull)
            .expect("a pull message");
        assert_eq!(message.payload(), &json!({}));
    }

    #[test]
    fn observed_state_payloads_reject_unknown_fields_and_malformed_shapes() {
        let extra = ControlMessage::new(
            ControlKind::StateAck,
            json!({ "boot_id": BOOT, "revision": 1, "extra": true }),
        )
        .expect("a control message");
        assert!(extra.payload_as::<StateAckPayload>().is_err());

        let missing = ControlMessage::new(ControlKind::StateAck, json!({ "boot_id": BOOT }))
            .expect("a control message");
        assert!(missing.payload_as::<StateAckPayload>().is_err());

        let extra_subscribe = ControlMessage::new(
            ControlKind::SubscribeObservedState,
            json!({ "acked_revision": 1, "extra": true }),
        )
        .expect("a control message");
        assert!(
            extra_subscribe
                .payload_as::<SubscribeObservedStatePayload>()
                .is_err()
        );

        let extra_pull =
            ControlMessage::new(ControlKind::PullStateSnapshot, json!({ "extra": true }))
                .expect("a control message");
        assert!(extra_pull.payload_as::<PullStateSnapshotPayload>().is_err());

        assert!(StateSnapshotPayload::new(" ", 0, state()).is_err());
        assert!(StateAckPayload::new(" ", 1).is_err());
        assert!(
            StateDeltaPayload::new(
                " ",
                ObservedDeltaDto::FirewallChanged {
                    revision: 1,
                    firewall: FirewallEnforcementDto::Enforced,
                }
            )
            .is_err()
        );
    }

    #[test]
    fn subscribe_control_kind_has_a_stable_name() {
        assert_eq!(
            ControlKind::SubscribeObservedState.as_str(),
            "subscribe_observed_state"
        );
    }

    #[test]
    fn observed_state_snapshot_rejects_secret_values_on_decode() {
        let snapshot = json!({
            "version": 1,
            "kind": "state_snapshot",
            "payload": {
                "boot_id": BOOT,
                "revision": 1,
                "state": {
                    "health": { "state": "healthy" },
                    "software_versions": { "agent": "password=hunter2" },
                    "capabilities": [],
                    "data_roots": [],
                    "firewall": { "state": "enforced" },
                    "instances": []
                }
            }
        });
        let message = ControlMessage::decode(snapshot.to_string().as_bytes()).expect("decodes");
        assert!(
            message.payload_as::<StateSnapshotPayload>().is_err(),
            "a secret software version must be refused"
        );

        let valid = StateSnapshotPayload::new(BOOT, 4, state()).expect("a valid snapshot");
        let decoded = round_trip(ControlKind::StateSnapshot, &valid);
        let typed = decoded
            .payload_as::<StateSnapshotPayload>()
            .expect("valid state decodes");
        assert_eq!(typed, valid);
    }

    #[test]
    fn observed_state_delta_payloads_reject_secret_values_on_decode() {
        let deltas = [
            json!({
                "change": "operation_progress",
                "revision": 2,
                "provider_id": "leaf-a",
                "kind": "vm",
                "operation_id": "op-1",
                "step": "Bearer abcdef0123456789"
            }),
            json!({
                "change": "operation_progress",
                "revision": 2,
                "provider_id": "leaf-a",
                "kind": "vm",
                "operation_id": "AKIAIOSFODNN7EXAMPLE"
            }),
            json!({
                "change": "instance_removed",
                "revision": 2,
                "provider_id": "https://user:pass@host",
                "kind": "vm"
            }),
            json!({
                "change": "software_versions_changed",
                "revision": 2,
                "software_versions": { "-----BEGIN RSA PRIVATE KEY-----": "1.0.0" }
            }),
            json!({
                "change": "data_roots_changed",
                "revision": 2,
                "data_roots": [{
                    "name": "volumes",
                    "available": false,
                    "writable": false,
                    "capacity_bytes": 10,
                    "free_bytes": 5,
                    "reason": "token=abc123"
                }]
            }),
            json!({
                "change": "health_changed",
                "revision": 2,
                "health": { "state": "degraded", "reason": "password=hunter2" }
            }),
            json!({
                "change": "firewall_changed",
                "revision": 2,
                "firewall": { "state": "unavailable", "reason": "secret=shhh" }
            }),
            json!({
                "change": "applied_config_changed",
                "revision": 2,
                "applied_config": {
                    "revision": 2,
                    "digest": "AKIAIOSFODNN7EXAMPLE",
                    "status": { "state": "applied" }
                }
            }),
            json!({
                "change": "capabilities_changed",
                "revision": 2,
                "capabilities": [{
                    "scope": "node",
                    "operation": "firewall",
                    "state": "unavailable",
                    "reason": "Bearer abcdef0123456789"
                }]
            }),
        ];
        for delta in deltas {
            let message = json!({
                "version": 1,
                "kind": "state_delta",
                "payload": { "boot_id": BOOT, "delta": delta }
            });
            let decoded = ControlMessage::decode(message.to_string().as_bytes()).expect("decodes");
            assert!(
                decoded.payload_as::<StateDeltaPayload>().is_err(),
                "a secret delta must be refused: {delta}"
            );
        }
    }
}
