//! Per-subsystem apply engine: ordering, rollback, and degraded bookkeeping.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use jiff::Timestamp;
use tokio::sync::Mutex;

use crate::document::DesiredConfig;
use crate::error::{ConfigError, FieldError, FieldErrorKind};
use crate::handle::ConfigHandle;
use crate::model::{Subsystem, SubsystemStatus, SubsystemStatuses};
use crate::secret::redacted;
use crate::store::{ApplyOutcome, ApplyPrecheck, NodeConfigStore};

/// Failure reported by one subsystem applier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct SubsystemFailure {
    reason: String,
}

impl SubsystemFailure {
    /// Creates a failure with a human-readable reason.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    /// Why the subsystem failed.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// Adapter that applies and rolls back one configuration subsystem.
///
/// Implementations live outside this crate. `apply` receives the new desired
/// document and the previous accepted document; `rollback` restores the state
/// described by the previous document. A firewall applier must preserve its
/// last-known-good filtering when `apply` fails and never install partial new
/// exposure.
#[async_trait]
pub trait SubsystemApplier: Send + Sync {
    /// Applies the desired configuration for this subsystem.
    async fn apply(
        &self,
        desired: &DesiredConfig,
        previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure>;

    /// Restores the state described by the previous accepted document.
    async fn rollback(&self, previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure>;
}

/// Registry holding one applier per configuration subsystem.
///
/// The engine refuses to apply a revision when any subsystem has no applier;
/// a missing applier is never treated as a no-op.
#[derive(Clone, Default)]
pub struct SubsystemAppliers {
    data_roots: Option<Arc<dyn SubsystemApplier>>,
    pools: Option<Arc<dyn SubsystemApplier>>,
    network: Option<Arc<dyn SubsystemApplier>>,
    firewall: Option<Arc<dyn SubsystemApplier>>,
    features: Option<Arc<dyn SubsystemApplier>>,
}

impl SubsystemAppliers {
    /// Creates an empty registry; register every subsystem before applying.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the applier for `subsystem`, replacing any previous one.
    #[must_use]
    pub fn with(mut self, subsystem: Subsystem, applier: Arc<dyn SubsystemApplier>) -> Self {
        match subsystem {
            Subsystem::DataRoots => self.data_roots = Some(applier),
            Subsystem::Pools => self.pools = Some(applier),
            Subsystem::Network => self.network = Some(applier),
            Subsystem::Firewall => self.firewall = Some(applier),
            Subsystem::Features => self.features = Some(applier),
        }
        self
    }

    /// Returns the applier registered for `subsystem`.
    fn get(&self, subsystem: Subsystem) -> Option<Arc<dyn SubsystemApplier>> {
        match subsystem {
            Subsystem::DataRoots => self.data_roots.clone(),
            Subsystem::Pools => self.pools.clone(),
            Subsystem::Network => self.network.clone(),
            Subsystem::Firewall => self.firewall.clone(),
            Subsystem::Features => self.features.clone(),
        }
    }

    /// Returns the first subsystem without an applier, in apply order.
    fn first_missing(&self) -> Option<Subsystem> {
        Subsystem::ALL
            .into_iter()
            .find(|subsystem| self.get(*subsystem).is_none())
    }
}

/// Outcome of one apply attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyResult {
    /// The desired revision applied and was persisted.
    Applied,
    /// The same revision and digest were already applied; nothing ran.
    Unchanged,
    /// Validation rejected the document; no applier ran and the file stayed
    /// untouched.
    Rejected {
        /// Structured field errors describing every rejected field.
        errors: Vec<FieldError>,
    },
    /// A subsystem failed; earlier subsystems were rolled back or degraded.
    Failed {
        /// The subsystem whose apply failed.
        subsystem: Subsystem,
        /// Why the subsystem failed.
        reason: String,
        /// Earlier subsystems restored in rollback order.
        rolled_back: Vec<Subsystem>,
        /// Subsystems whose rollback failed and are now degraded.
        degraded: Vec<Subsystem>,
    },
}

/// Result of one apply attempt, including the persisted bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    outcome: ApplyResult,
    applied_revision: u64,
    digest: String,
    subsystem_statuses: SubsystemStatuses,
    restart_required_fields: Vec<FieldError>,
    new_exposure_refused: bool,
}

impl ApplyReport {
    /// What the apply attempt did.
    #[must_use]
    pub fn outcome(&self) -> &ApplyResult {
        &self.outcome
    }

    /// The last successfully applied desired revision.
    #[must_use]
    pub fn applied_revision(&self) -> u64 {
        self.applied_revision
    }

    /// The digest of the last successfully applied desired revision.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The persisted per-subsystem statuses after this attempt.
    #[must_use]
    pub fn subsystem_statuses(&self) -> &SubsystemStatuses {
        &self.subsystem_statuses
    }

    /// Fields in the rejected document that require a restart.
    #[must_use]
    pub fn restart_required_fields(&self) -> &[FieldError] {
        &self.restart_required_fields
    }

    /// Whether this attempt refused new exposure, such as after a firewall
    /// failure or a failed rollback.
    #[must_use]
    pub fn new_exposure_refused(&self) -> bool {
        self.new_exposure_refused
    }
}

/// What one rollback pass restored and what failed to restore.
struct RollbackOutcome {
    rolled_back: Vec<Subsystem>,
    degraded: Vec<(Subsystem, String)>,
}

/// Serializes applies, runs subsystems in order, and owns rollback bookkeeping.
///
/// One apply at a time holds the engine lock. A later successful apply resets
/// every subsystem status to [`SubsystemStatus::Applied`] and clears the
/// new-exposure refusal; a degraded status therefore persists until the next
/// successful apply.
pub struct ApplyEngine {
    store: Arc<NodeConfigStore>,
    appliers: SubsystemAppliers,
    config_handle: Option<ConfigHandle>,
    apply_lock: Mutex<()>,
    new_exposure_refused: AtomicBool,
}

impl ApplyEngine {
    /// Creates an engine over `store` and `appliers`.
    #[must_use]
    pub fn new(store: Arc<NodeConfigStore>, appliers: SubsystemAppliers) -> Self {
        Self {
            store,
            appliers,
            config_handle: None,
            apply_lock: Mutex::new(()),
            new_exposure_refused: AtomicBool::new(false),
        }
    }

    /// Publishes each successfully applied snapshot to `handle`.
    ///
    /// Failures, degraded rollbacks, and unchanged revisions leave the
    /// previous snapshot in place.
    #[must_use]
    pub fn with_config_handle(mut self, handle: ConfigHandle) -> Self {
        self.config_handle = Some(handle);
        self
    }

    /// Whether the engine currently allows new network exposure.
    #[must_use]
    pub fn accepts_new_exposure(&self) -> bool {
        !self.new_exposure_refused.load(Ordering::Acquire)
    }

    /// Whether the engine currently refuses new network exposure.
    #[must_use]
    pub fn new_exposure_refused(&self) -> bool {
        self.new_exposure_refused.load(Ordering::Acquire)
    }

    /// Validates and applies `desired`, persisting bookkeeping on success.
    ///
    /// Applies subsystems in the fixed order `data_roots -> pools -> network
    /// -> firewall -> features`. A subsystem failure rolls back the earlier
    /// applied subsystems in reverse order, never applies later subsystems,
    /// and keeps the previous desired document. A failed rollback records
    /// [`SubsystemStatus::Degraded`] and refuses new exposure. A firewall
    /// failure never calls the firewall applier's rollback and refuses new
    /// exposure.
    ///
    /// # Errors
    /// Returns [`ConfigError::RevisionConflict`] for an older revision or a
    /// same revision with another digest, and persistence or lock errors. A
    /// rejected document is returned as [`ApplyResult::Rejected`] inside the
    /// report.
    pub async fn apply(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
    ) -> Result<ApplyReport, ConfigError> {
        let _apply_guard = self.apply_lock.lock().await;
        let previous = match self.store.precheck_desired(&desired)? {
            ApplyPrecheck::Unchanged { revision, digest } => {
                return Ok(self.report_unchanged(revision, digest));
            }
            ApplyPrecheck::Invalid { errors } => return Ok(self.report_rejected(errors)),
            ApplyPrecheck::Ready { previous } => previous,
        };
        if let Some(subsystem) = self.appliers.first_missing() {
            return Ok(self.report_missing_applier(subsystem));
        }

        let mut applied = Vec::new();
        let mut failure = None;
        for subsystem in Subsystem::ALL {
            let Some(adapter) = self.appliers.get(subsystem) else {
                failure = Some((subsystem, missing_applier_reason(subsystem)));
                break;
            };
            match adapter.apply(&desired, previous.as_ref()).await {
                Ok(()) => applied.push(subsystem),
                Err(error) => {
                    failure = Some((subsystem, error.reason().to_owned()));
                    break;
                }
            }
        }

        let Some((failed_subsystem, reason)) = failure else {
            return self.commit_success(desired, now, previous.as_ref()).await;
        };

        let firewall_failed = failed_subsystem == Subsystem::Firewall;
        let rollback = self.rollback_applied(&applied, previous.as_ref()).await;
        let refused = self.new_exposure_refused.load(Ordering::Acquire)
            || firewall_failed
            || !rollback.degraded.is_empty();
        self.new_exposure_refused.store(refused, Ordering::Release);

        let mut statuses = self.persisted_statuses();
        if !rollback.degraded.is_empty() {
            for (subsystem, failure) in &rollback.degraded {
                statuses.set(
                    *subsystem,
                    SubsystemStatus::Degraded {
                        reason: redacted(failure).to_owned(),
                    },
                );
            }
            self.store.record_applied_statuses(statuses.clone())?;
        }
        let snapshot = self.store.snapshot();
        Ok(ApplyReport {
            outcome: ApplyResult::Failed {
                subsystem: failed_subsystem,
                reason,
                rolled_back: rollback.rolled_back,
                degraded: rollback
                    .degraded
                    .into_iter()
                    .map(|(subsystem, _)| subsystem)
                    .collect(),
            },
            applied_revision: snapshot.applied_revision(),
            digest: snapshot.applied_digest().to_owned(),
            subsystem_statuses: statuses,
            restart_required_fields: Vec::new(),
            new_exposure_refused: refused,
        })
    }

    /// Commits the new revision after every subsystem applied.
    async fn commit_success(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
        previous: Option<&DesiredConfig>,
    ) -> Result<ApplyReport, ConfigError> {
        match self
            .store
            .commit_applied(desired, now, SubsystemStatuses::all_applied())
        {
            Ok(outcome) => {
                self.new_exposure_refused.store(false, Ordering::Release);
                let snapshot = self.store.snapshot();
                let (result, revision, digest) = match outcome {
                    ApplyOutcome::Applied { revision, digest } => {
                        if let Some(handle) = &self.config_handle {
                            handle.replace(snapshot.clone());
                        }
                        (ApplyResult::Applied, revision, digest)
                    }
                    ApplyOutcome::Unchanged { revision, digest } => {
                        (ApplyResult::Unchanged, revision, digest)
                    }
                };
                Ok(ApplyReport {
                    outcome: result,
                    applied_revision: revision,
                    digest,
                    subsystem_statuses: snapshot
                        .applied()
                        .subsystems()
                        .cloned()
                        .unwrap_or_else(SubsystemStatuses::all_applied),
                    restart_required_fields: Vec::new(),
                    new_exposure_refused: false,
                })
            }
            Err(error) => {
                // The revision did not persist; revert every subsystem that
                // applied before returning the commit failure.
                let rollback = self.rollback_applied(&Subsystem::ALL, previous).await;
                if !rollback.degraded.is_empty() {
                    self.new_exposure_refused.store(true, Ordering::Release);
                    let mut statuses = self.persisted_statuses();
                    for (subsystem, failure) in &rollback.degraded {
                        statuses.set(
                            *subsystem,
                            SubsystemStatus::Degraded {
                                reason: redacted(failure).to_owned(),
                            },
                        );
                    }
                    let _ = self.store.record_applied_statuses(statuses);
                }
                Err(error)
            }
        }
    }

    /// Rolls back `applied` subsystems in reverse order.
    async fn rollback_applied(
        &self,
        applied: &[Subsystem],
        previous: Option<&DesiredConfig>,
    ) -> RollbackOutcome {
        let mut rolled_back = Vec::new();
        let mut degraded = Vec::new();
        for &subsystem in applied.iter().rev() {
            let Some(adapter) = self.appliers.get(subsystem) else {
                degraded.push((subsystem, missing_applier_reason(subsystem)));
                continue;
            };
            match adapter.rollback(previous).await {
                Ok(()) => rolled_back.push(subsystem),
                Err(failure) => degraded.push((subsystem, failure.reason().to_owned())),
            }
        }
        RollbackOutcome {
            rolled_back,
            degraded,
        }
    }

    /// The persisted statuses of the current applied revision.
    fn persisted_statuses(&self) -> SubsystemStatuses {
        self.store
            .snapshot()
            .applied()
            .subsystems()
            .cloned()
            .unwrap_or_else(SubsystemStatuses::all_applied)
    }

    /// Builds the report for an already-applied revision.
    fn report_unchanged(&self, revision: u64, digest: String) -> ApplyReport {
        ApplyReport {
            outcome: ApplyResult::Unchanged,
            applied_revision: revision,
            digest,
            subsystem_statuses: self.persisted_statuses(),
            restart_required_fields: Vec::new(),
            new_exposure_refused: self.new_exposure_refused.load(Ordering::Acquire),
        }
    }

    /// Builds the report for a document rejected by validation.
    fn report_rejected(&self, errors: Vec<FieldError>) -> ApplyReport {
        let restart_required_fields = errors
            .iter()
            .filter(|error| error.kind == FieldErrorKind::RestartRequired)
            .cloned()
            .collect();
        let snapshot = self.store.snapshot();
        ApplyReport {
            outcome: ApplyResult::Rejected { errors },
            applied_revision: snapshot.applied_revision(),
            digest: snapshot.applied_digest().to_owned(),
            subsystem_statuses: self.persisted_statuses(),
            restart_required_fields,
            new_exposure_refused: self.new_exposure_refused.load(Ordering::Acquire),
        }
    }

    /// Builds the fail-closed report for a missing subsystem applier.
    fn report_missing_applier(&self, subsystem: Subsystem) -> ApplyReport {
        self.new_exposure_refused.store(true, Ordering::Release);
        let snapshot = self.store.snapshot();
        ApplyReport {
            outcome: ApplyResult::Failed {
                subsystem,
                reason: missing_applier_reason(subsystem),
                rolled_back: Vec::new(),
                degraded: Vec::new(),
            },
            applied_revision: snapshot.applied_revision(),
            digest: snapshot.applied_digest().to_owned(),
            subsystem_statuses: self.persisted_statuses(),
            restart_required_fields: Vec::new(),
            new_exposure_refused: true,
        }
    }
}

/// The reason reported when a subsystem has no registered applier.
fn missing_applier_reason(subsystem: Subsystem) -> String {
    format!(
        "no applier registered for subsystem `{}`",
        subsystem.as_str()
    )
}
