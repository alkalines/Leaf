//! The observed lifecycle of a server instance and its reconciliation records.
//!
//! A node reports what it observes; the panel keeps that observation beside its
//! own [`crate::ServerStatus`] so the two never become confused. Drift, missing
//! instances, and orphan listings are recorded here as data the application
//! layer can act on.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The reason recorded when a node restarted during an in-flight operation.
pub const INTERRUPTED_BY_RESTART: &str = "interrupted_by_restart";

/// The observed lifecycle of one instance, separate from the panel's server
/// status.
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

    /// Whether the lifecycle describes an operation still running on the node.
    ///
    /// Drift is never re-issued while an operation is in flight, so a node
    /// still creating, installing, starting, stopping, restoring, or deleting
    /// an instance is never fought by the panel.
    #[must_use]
    pub fn is_in_flight(&self) -> bool {
        matches!(
            self,
            Self::Creating
                | Self::Installing
                | Self::Starting
                | Self::Stopping
                | Self::Restoring
                | Self::Deleting
        )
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

/// The latest observation of one server's instance.
///
/// The record is stored beside the server's own status and never drives a
/// status transition by itself. Progress and step belong to the node operation
/// named by `operation_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ObservedInstanceStateRepr")]
pub struct ObservedInstanceState {
    lifecycle: ObservedLifecycle,
    operation_id: Option<String>,
    progress: Option<u8>,
    step: Option<String>,
    updated_at: Timestamp,
    observed_at: Timestamp,
    missing: bool,
}

/// The unvalidated shape serde reads before [`ObservedInstanceState`] checks its
/// invariants.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObservedInstanceStateRepr {
    lifecycle: ObservedLifecycle,
    #[serde(default)]
    operation_id: Option<String>,
    #[serde(default)]
    progress: Option<u8>,
    #[serde(default)]
    step: Option<String>,
    updated_at: Timestamp,
    observed_at: Timestamp,
    #[serde(default)]
    missing: bool,
}

impl TryFrom<ObservedInstanceStateRepr> for ObservedInstanceState {
    type Error = DomainError;

    fn try_from(repr: ObservedInstanceStateRepr) -> Result<Self, Self::Error> {
        Self::restore(
            repr.lifecycle,
            repr.operation_id,
            repr.progress,
            repr.step,
            repr.updated_at,
            repr.observed_at,
            repr.missing,
        )
    }
}

impl ObservedInstanceState {
    /// Build an observation of `lifecycle` without an in-flight operation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an invariant is invalid; a
    /// lifecycle without operation fields always satisfies them.
    pub fn new(
        lifecycle: ObservedLifecycle,
        updated_at: Timestamp,
        observed_at: Timestamp,
    ) -> Result<Self, DomainError> {
        Self::restore(lifecycle, None, None, None, updated_at, observed_at, false)
    }

    /// Build an observation that records the instance as absent from the node.
    #[must_use]
    pub fn missing(observed_at: Timestamp) -> Self {
        Self {
            lifecycle: ObservedLifecycle::Unknown,
            operation_id: None,
            progress: None,
            step: None,
            updated_at: observed_at,
            observed_at,
            missing: true,
        }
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

    /// Mark the observed instance as absent from the node.
    pub fn mark_missing(&mut self, observed_at: Timestamp) {
        self.missing = true;
        self.observed_at = observed_at;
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

    /// When the node last changed the observed instance record.
    #[must_use]
    pub fn updated_at(&self) -> Timestamp {
        self.updated_at
    }

    /// When the panel recorded this observation.
    #[must_use]
    pub fn observed_at(&self) -> Timestamp {
        self.observed_at
    }

    /// Whether the node reported the instance as absent.
    #[must_use]
    pub fn is_missing(&self) -> bool {
        self.missing
    }

    fn restore(
        lifecycle: ObservedLifecycle,
        operation_id: Option<String>,
        progress: Option<u8>,
        step: Option<String>,
        updated_at: Timestamp,
        observed_at: Timestamp,
        missing: bool,
    ) -> Result<Self, DomainError> {
        if let Some(operation_id) = &operation_id {
            require_text("operation_id", operation_id)?;
        }
        if let Some(step) = &step {
            require_text("step", step)?;
        }
        validate_progress(progress)?;
        Ok(Self {
            lifecycle,
            operation_id,
            progress,
            step,
            updated_at,
            observed_at,
            missing,
        })
    }
}

/// The power state the panel wants a server to be in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesiredPower {
    /// The panel wants the instance running.
    Running,
    /// The panel wants the instance stopped.
    Stopped,
}

/// A recorded disagreement between the panel's desired power state and what the
/// node observes, with the re-issue attempt history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftRecord {
    desired: DesiredPower,
    observed: ObservedLifecycle,
    detected_at: Timestamp,
    attempts: u32,
    last_attempt_at: Option<Timestamp>,
    next_attempt_at: Timestamp,
    persistent: bool,
    last_error: Option<String>,
}

impl DriftRecord {
    /// Record a new drift first detected at `detected_at`.
    ///
    /// The first re-issue is due immediately, so `next_attempt_at` starts at
    /// `detected_at`.
    #[must_use]
    pub fn new(desired: DesiredPower, observed: ObservedLifecycle, detected_at: Timestamp) -> Self {
        Self {
            desired,
            observed,
            detected_at,
            attempts: 0,
            last_attempt_at: None,
            next_attempt_at: detected_at,
            persistent: false,
            last_error: None,
        }
    }

    /// The power state the panel desires.
    #[must_use]
    pub fn desired(&self) -> DesiredPower {
        self.desired
    }

    /// The lifecycle the node last reported while the drift persists.
    #[must_use]
    pub fn observed(&self) -> ObservedLifecycle {
        self.observed
    }

    /// When the drift was first detected.
    #[must_use]
    pub fn detected_at(&self) -> Timestamp {
        self.detected_at
    }

    /// How many times the desired action was re-issued.
    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// When the desired action was last re-issued.
    #[must_use]
    pub fn last_attempt_at(&self) -> Option<Timestamp> {
        self.last_attempt_at
    }

    /// When the next re-issue becomes due.
    #[must_use]
    pub fn next_attempt_at(&self) -> Timestamp {
        self.next_attempt_at
    }

    /// Whether the drift survived enough re-issues to be surfaced to operators.
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        self.persistent
    }

    /// The last re-issue failure, when the node refused or was unreachable.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Whether a re-issue is due at `now`.
    #[must_use]
    pub fn is_due(&self, now: Timestamp) -> bool {
        now >= self.next_attempt_at
    }

    /// Update the observed lifecycle while the drift persists.
    pub fn observe(&mut self, observed: ObservedLifecycle) {
        self.observed = observed;
    }

    /// Record one re-issue attempt and schedule the next one.
    ///
    /// `persistent_after` is the attempt count at which the drift becomes
    /// persistent. `error` is the re-issue failure, when the node refused it.
    pub fn record_attempt(
        &mut self,
        at: Timestamp,
        next_attempt_at: Timestamp,
        persistent_after: u32,
        error: Option<String>,
    ) {
        self.attempts = self.attempts.saturating_add(1);
        self.last_attempt_at = Some(at);
        self.next_attempt_at = next_attempt_at;
        self.persistent = self.attempts >= persistent_after;
        self.last_error = error;
    }
}

/// An observed provider instance the panel has no server for on that node.
///
/// Orphans are listed for an operator to inspect and are never adopted into a
/// server record automatically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanInstance {
    provider_id: String,
    kind: String,
    lifecycle: ObservedLifecycle,
    operation_id: Option<String>,
    updated_at: Timestamp,
}

impl OrphanInstance {
    /// Build an orphan record, refusing blank identifiers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the provider id, kind, or
    /// operation id is blank.
    pub fn new(
        provider_id: impl Into<String>,
        kind: impl Into<String>,
        lifecycle: ObservedLifecycle,
        operation_id: Option<String>,
        updated_at: Timestamp,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        let kind = kind.into();
        require_text("provider_id", &provider_id)?;
        require_text("kind", &kind)?;
        if let Some(operation_id) = &operation_id {
            require_text("operation_id", operation_id)?;
        }
        Ok(Self {
            provider_id,
            kind,
            lifecycle,
            operation_id,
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
    pub fn kind(&self) -> &str {
        &self.kind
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

    /// When the node last changed the instance record.
    #[must_use]
    pub fn updated_at(&self) -> Timestamp {
        self.updated_at
    }
}

/// Reject a blank text field.
fn require_text(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::validation(field, "blank"));
    }
    Ok(())
}

/// Reject progress above 100 percent.
fn validate_progress(progress: Option<u8>) -> Result<(), DomainError> {
    if progress.is_some_and(|value| value > 100) {
        return Err(DomainError::validation("progress", "above 100"));
    }
    Ok(())
}
