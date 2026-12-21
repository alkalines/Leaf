//! Observed-state reconciliation: correlates node observations with panel
//! servers, records drift, lists orphans, flags missing instances, and recovers
//! operations interrupted by a node restart.
//!
//! The node never mutates panel records. This service is the panel's own
//! decision point: it records what the node observed beside each server's
//! status, and only acts through the domain's transition methods or the node
//! gateway.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use domain_backups::RestoreRepository;
use domain_nodes::gateway::{InstanceRef, PowerAction as NodePowerAction};
use domain_nodes::{
    NodeGateway, NodeObservedState, NodeRepository, ObservedInstance,
    ObservedLifecycle as NodeObservedLifecycle,
};
use domain_operations::{TaskRepository, TaskSubject, TaskType};
pub use domain_servers::INTERRUPTED_BY_RESTART;
use domain_servers::{
    DesiredPower, DriftRecord, ObservedInstanceState, ObservedLifecycle, OrphanInstance, Server,
    ServerRepository, ServerStatus,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

/// The first delay before a drift is re-issued again, in seconds.
pub const DRIFT_BACKOFF_INITIAL_SECS: i64 = 30;

/// The longest delay between drift re-issues, in seconds.
pub const DRIFT_BACKOFF_MAX_SECS: i64 = 600;

/// How many re-issues make a drift persistent and visible to operators.
pub const DRIFT_PERSISTENT_AFTER_ATTEMPTS: u32 = 3;

/// The panel-side resynchronization hooks a new boot id triggers.
///
/// The node agent and configuration push live outside this crate; the
/// composition root adapts them to this port.
#[async_trait]
pub trait NodeResync: Send + Sync {
    /// Ask the node for a fresh full observed-state snapshot.
    ///
    /// # Errors
    ///
    /// Propagates transport failures.
    async fn request_snapshot(&self, node: NodeId) -> Result<(), DomainError>;

    /// Push the node's latest pending desired configuration revision.
    ///
    /// # Errors
    ///
    /// Propagates storage and transport failures.
    async fn push_pending_config(&self, node: NodeId) -> Result<(), DomainError>;
}

/// What one reconciliation pass changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconciliationOutcome {
    boot_restarted: bool,
    recorded: usize,
    missing: usize,
    orphans: usize,
    drifts: usize,
    reissued: usize,
    interrupted: usize,
    snapshot_requested: bool,
    config_pushed: bool,
}

impl ReconciliationOutcome {
    /// Whether the snapshot carried a new boot id.
    #[must_use]
    pub fn boot_restarted(&self) -> bool {
        self.boot_restarted
    }

    /// How many servers received a fresh observation.
    #[must_use]
    pub fn recorded(&self) -> usize {
        self.recorded
    }

    /// How many servers were reported missing by a ready node.
    #[must_use]
    pub fn missing(&self) -> usize {
        self.missing
    }

    /// How many observed instances were listed as orphans.
    #[must_use]
    pub fn orphans(&self) -> usize {
        self.orphans
    }

    /// How many servers carry a drift after this pass.
    #[must_use]
    pub fn drifts(&self) -> usize {
        self.drifts
    }

    /// How many drift re-issues were sent to the node.
    #[must_use]
    pub fn reissued(&self) -> usize {
        self.reissued
    }

    /// How many interrupted servers were recovered.
    #[must_use]
    pub fn interrupted(&self) -> usize {
        self.interrupted
    }

    /// Whether a fresh snapshot was requested after a boot-id change.
    #[must_use]
    pub fn snapshot_requested(&self) -> bool {
        self.snapshot_requested
    }

    /// Whether the node's desired configuration was re-pushed.
    #[must_use]
    pub fn config_pushed(&self) -> bool {
        self.config_pushed
    }
}

/// One server's recorded drift, paired with its identifier for listings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDrift {
    server_id: ServerId,
    record: DriftRecord,
}

impl ServerDrift {
    /// The drifting server.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The drift record.
    #[must_use]
    pub fn record(&self) -> &DriftRecord {
        &self.record
    }
}

/// Correlates node observations with panel servers and reconciles drift.
pub struct ReconciliationService {
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    tasks: Arc<dyn TaskRepository>,
    restores: Arc<dyn RestoreRepository>,
    resync: Arc<dyn NodeResync>,
    clock: Arc<dyn Clock>,
}

impl ReconciliationService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        gateway: Arc<dyn NodeGateway>,
        tasks: Arc<dyn TaskRepository>,
        restores: Arc<dyn RestoreRepository>,
        resync: Arc<dyn NodeResync>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            servers,
            nodes,
            gateway,
            tasks,
            restores,
            resync,
            clock,
        }
    }

    /// Record one server's observed instance without touching its status.
    ///
    /// The observation is stored as-is; any business transition remains a
    /// separate decision, so an observation can never bypass the state machine.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// storage failures.
    pub async fn record_observed_instance(
        &self,
        server_id: ServerId,
        observed: ObservedInstanceState,
    ) -> Result<Server, DomainError> {
        let mut server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        server.record_observed_instance(observed);
        self.servers.update(&server).await?;
        Ok(server)
    }

    /// Ingest a node's full observed-state snapshot and reconcile its servers.
    ///
    /// A new boot id marks in-flight operations on that node failed with
    /// [`INTERRUPTED_BY_RESTART`], requests a fresh snapshot, and re-pushes the
    /// node's desired configuration. Observed instances are matched to servers
    /// only on the reporting node, so a report can never change another node's
    /// server ownership.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage, gateway, and resynchronization failures.
    pub async fn apply_observed_state(
        &self,
        node_id: NodeId,
        snapshot: NodeObservedState,
    ) -> Result<ReconciliationOutcome, DomainError> {
        let now = self.clock.now();
        let mut node = self
            .nodes
            .find_by_id(node_id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let previous_boot = node
            .observed_state()
            .map(|state| state.boot_id().to_owned());
        let boot_restarted = previous_boot
            .as_deref()
            .is_some_and(|previous| previous != snapshot.boot_id());
        let mut outcome = ReconciliationOutcome {
            boot_restarted,
            ..ReconciliationOutcome::default()
        };

        if boot_restarted {
            outcome.interrupted = self.recover_interrupted_operations(node_id, now).await?;
        }
        self.reconcile_instances(node_id, &snapshot, now, &mut outcome)
            .await?;

        node.record_observed_state(snapshot, now);
        self.nodes.update(&node).await?;

        if boot_restarted {
            self.resync.request_snapshot(node_id).await?;
            outcome.snapshot_requested = true;
            self.resync.push_pending_config(node_id).await?;
            outcome.config_pushed = true;
        }

        Ok(outcome)
    }

    /// Observed instances on `node` that no panel server on that node owns.
    ///
    /// Orphans are read from the node's stored snapshot and never adopted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage failures.
    pub async fn orphans(&self, node_id: NodeId) -> Result<Vec<OrphanInstance>, DomainError> {
        let node = self
            .nodes
            .find_by_id(node_id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let Some(snapshot) = node.observed_state() else {
            return Ok(Vec::new());
        };
        let servers = self.servers.list_by_node(node_id).await?;
        let owned: BTreeSet<&str> = servers
            .iter()
            .filter_map(|server| server.provider_id())
            .collect();
        let mut orphans = Vec::new();
        for instance in snapshot.instances() {
            if owned.contains(instance.provider_id()) {
                continue;
            }
            orphans.push(OrphanInstance::new(
                instance.provider_id().to_owned(),
                instance.kind().as_str().to_owned(),
                map_lifecycle(instance.lifecycle()),
                instance.operation_id().map(ToOwned::to_owned),
                instance.updated_at(),
            )?);
        }
        Ok(orphans)
    }

    /// Every server on `node` that currently carries a drift record.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn drifts(&self, node_id: NodeId) -> Result<Vec<ServerDrift>, DomainError> {
        let mut drifts = Vec::new();
        for server in self.servers.list_by_node(node_id).await? {
            if let Some(record) = server.drift() {
                drifts.push(ServerDrift {
                    server_id: server.id(),
                    record: record.clone(),
                });
            }
        }
        Ok(drifts)
    }

    /// The drift record of one server, when it has one.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn drift_for(&self, server_id: ServerId) -> Result<Option<DriftRecord>, DomainError> {
        let Some(server) = self.servers.find_by_id(server_id).await? else {
            return Ok(None);
        };
        Ok(server.drift().cloned())
    }

    async fn reconcile_instances(
        &self,
        node_id: NodeId,
        snapshot: &NodeObservedState,
        now: jiff::Timestamp,
        outcome: &mut ReconciliationOutcome,
    ) -> Result<(), DomainError> {
        let mut servers = self.servers.list_by_node(node_id).await?;
        let observed: BTreeMap<&str, &ObservedInstance> = snapshot
            .instances()
            .iter()
            .map(|instance| (instance.provider_id(), instance))
            .collect();
        let owned: BTreeSet<&str> = servers
            .iter()
            .filter_map(|server| server.provider_id())
            .collect();
        outcome.orphans = snapshot
            .instances()
            .iter()
            .filter(|instance| !owned.contains(instance.provider_id()))
            .count();
        let ready = snapshot.health().is_healthy();

        for server in &mut servers {
            let Some(provider_id) = server.provider_id().map(ToOwned::to_owned) else {
                continue;
            };
            let mut changed = false;
            if let Some(instance) = observed.get(provider_id.as_str()) {
                let record = observed_state_from_node(instance, snapshot.observed_at())?;
                let lifecycle = record.lifecycle();
                if server.observed_instance() != Some(&record) {
                    server.record_observed_instance(record);
                    changed = true;
                }
                outcome.recorded += 1;
                let (attempted, drift_changed) =
                    self.reconcile_drift(server, lifecycle, now).await?;
                if attempted {
                    outcome.reissued += 1;
                }
                if server.drift().is_some() {
                    outcome.drifts += 1;
                }
                changed |= drift_changed;
            } else if ready {
                outcome.missing += 1;
                if !server.is_missing() {
                    server.mark_missing(now);
                    changed = true;
                }
            }
            if changed {
                self.servers.update(server).await?;
            }
        }
        Ok(())
    }

    /// Reconcile one server's desired power state against its observation.
    ///
    /// Returns whether a power action was re-issued and whether the server
    /// record changed.
    async fn reconcile_drift(
        &self,
        server: &mut Server,
        observed: ObservedLifecycle,
        now: jiff::Timestamp,
    ) -> Result<(bool, bool), DomainError> {
        let desired = match server.status() {
            ServerStatus::Running => DesiredPower::Running,
            ServerStatus::Stopped => DesiredPower::Stopped,
            _ => {
                let changed = server.drift().is_some();
                server.clear_drift();
                return Ok((false, changed));
            }
        };
        let resolved = matches!(
            (desired, observed),
            (DesiredPower::Running, ObservedLifecycle::Running)
                | (DesiredPower::Stopped, ObservedLifecycle::Stopped)
        );
        if resolved {
            let changed = server.drift().is_some();
            server.clear_drift();
            return Ok((false, changed));
        }

        // An operation already running on the node is never fought with a
        // second power request.
        let in_flight = observed.is_in_flight()
            || server
                .observed_instance()
                .and_then(ObservedInstanceState::operation_id)
                .is_some();
        if in_flight {
            return Ok((false, false));
        }

        let drift_applies = matches!(
            (desired, observed),
            (DesiredPower::Running, ObservedLifecycle::Stopped)
                | (DesiredPower::Stopped, ObservedLifecycle::Running)
        );
        if !drift_applies {
            return Ok((false, false));
        }

        let mut record = match server.drift().cloned() {
            Some(existing) if existing.desired() == desired => existing,
            _ => DriftRecord::new(desired, observed, now),
        };
        record.observe(observed);
        let mut changed = server.drift() != Some(&record);
        let mut attempted = false;
        if record.is_due(now) {
            let Some(provider_id) = server.provider_id().map(ToOwned::to_owned) else {
                return Ok((false, changed));
            };
            let action = match desired {
                DesiredPower::Running => NodePowerAction::Start,
                DesiredPower::Stopped => NodePowerAction::Stop,
            };
            let instance = InstanceRef::parse(server.kind().as_str(), &provider_id)?;
            let error = self
                .gateway
                .power_instance(server.node_id(), &instance, action)
                .await
                .err()
                .map(|error| error.to_string());
            let next = after(now, drift_backoff_secs(record.attempts()));
            record.record_attempt(now, next, DRIFT_PERSISTENT_AFTER_ATTEMPTS, error);
            attempted = true;
            changed = true;
        }
        if changed {
            server.record_drift(record);
        }
        Ok((attempted, changed))
    }

    async fn recover_interrupted_operations(
        &self,
        node_id: NodeId,
        now: jiff::Timestamp,
    ) -> Result<usize, DomainError> {
        let mut recovered = 0;
        for mut server in self.servers.list_by_node(node_id).await? {
            let mut changed = false;
            match server.status() {
                ServerStatus::Provisioning => {
                    server.mark_failed(INTERRUPTED_BY_RESTART);
                    self.finish_task(TaskType::Provision, server.id()).await?;
                    changed = true;
                }
                ServerStatus::Installing => {
                    let _ = server.fail_install(INTERRUPTED_BY_RESTART);
                    for task_type in [TaskType::Provision, TaskType::Rebuild] {
                        self.finish_task(task_type, server.id()).await?;
                    }
                    changed = true;
                }
                ServerStatus::RestoringBackup => {
                    let _ = server.fail_restore(INTERRUPTED_BY_RESTART);
                    self.finish_task(TaskType::Restore, server.id()).await?;
                    changed = true;
                }
                _ => {}
            }
            if changed {
                self.servers.update(&server).await?;
                recovered += 1;
            }
            for mut restore in self.restores.list_by_server(server.id()).await? {
                if restore.is_in_progress() {
                    let reason =
                        format!("{INTERRUPTED_BY_RESTART}: the node restarted during the restore");
                    let _ = restore.fail(reason, now);
                    self.restores.update(&restore).await?;
                }
            }
        }
        Ok(recovered)
    }

    async fn finish_task(
        &self,
        task_type: TaskType,
        server_id: ServerId,
    ) -> Result<(), DomainError> {
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            TaskSubject::Server(server_id),
            Err(INTERRUPTED_BY_RESTART.to_owned()),
        )
        .await
    }
}

/// Map a node's observed instance onto the panel's stored observation.
fn observed_state_from_node(
    instance: &ObservedInstance,
    observed_at: jiff::Timestamp,
) -> Result<ObservedInstanceState, DomainError> {
    let state = ObservedInstanceState::new(
        map_lifecycle(instance.lifecycle()),
        instance.updated_at(),
        observed_at,
    )?;
    match instance.operation_id() {
        Some(operation_id) => {
            state.with_operation(operation_id, instance.progress(), instance.step())
        }
        None => Ok(state),
    }
}

/// Map the node's observed lifecycle onto the panel's observed model.
fn map_lifecycle(lifecycle: NodeObservedLifecycle) -> ObservedLifecycle {
    match lifecycle {
        NodeObservedLifecycle::Creating => ObservedLifecycle::Creating,
        NodeObservedLifecycle::Installing => ObservedLifecycle::Installing,
        NodeObservedLifecycle::Starting => ObservedLifecycle::Starting,
        NodeObservedLifecycle::Running => ObservedLifecycle::Running,
        NodeObservedLifecycle::Stopping => ObservedLifecycle::Stopping,
        NodeObservedLifecycle::Stopped => ObservedLifecycle::Stopped,
        NodeObservedLifecycle::Failed => ObservedLifecycle::Failed,
        NodeObservedLifecycle::Restoring => ObservedLifecycle::Restoring,
        NodeObservedLifecycle::Deleting => ObservedLifecycle::Deleting,
        NodeObservedLifecycle::Unknown => ObservedLifecycle::Unknown,
    }
}

/// The delay after `attempts` completed re-issues, doubling to the cap.
fn drift_backoff_secs(attempts: u32) -> i64 {
    let exponent = attempts.min(5);
    (DRIFT_BACKOFF_INITIAL_SECS << exponent).min(DRIFT_BACKOFF_MAX_SECS)
}

/// An instant `seconds` after `now`.
fn after(now: jiff::Timestamp, seconds: i64) -> jiff::Timestamp {
    now + jiff::SignedDuration::from_secs(seconds)
}
