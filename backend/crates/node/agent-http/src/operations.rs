//! The operation registry: long-running actions answer a handle and report
//! steps, progress and their outcome through `node.operation`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agent_api::{ActionError, Operation};
use agent_core::backups::BackupProgressSink;
use agent_core::provider::{ExternalId, ProgressSink};
use async_trait::async_trait;
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use serde_json::Value;

/// The default time a finished operation stays readable, in milliseconds.
pub const DEFAULT_RETENTION_MS: u64 = 5 * 60 * 1_000;

/// One stored operation with the time it finished, when it did.
#[derive(Debug, Clone)]
struct StoredOperation {
    operation: Operation,
    finished_at_ms: Option<i64>,
}

/// The operations the agent holds.
pub struct OperationRegistry {
    clock: Arc<dyn Clock>,
    retention_ms: u64,
    next_id: AtomicU64,
    operations: Mutex<BTreeMap<String, StoredOperation>>,
}

impl OperationRegistry {
    /// Build a registry reading `clock` and keeping finished operations for
    /// `retention_ms`.
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>, retention_ms: u64) -> Self {
        Self {
            clock,
            retention_ms,
            next_id: AtomicU64::new(0),
            operations: Mutex::new(BTreeMap::new()),
        }
    }

    /// Build a registry reading the host clock.
    #[must_use]
    pub fn system() -> Self {
        Self::new(Arc::new(SystemClock), DEFAULT_RETENTION_MS)
    }

    /// The clock the registry reads.
    #[must_use]
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// The retention window.
    #[must_use]
    pub fn retention_ms(&self) -> u64 {
        self.retention_ms
    }

    fn now_ms(&self) -> i64 {
        self.clock.now().as_millisecond()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, StoredOperation>> {
        self.operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn prune(map: &mut BTreeMap<String, StoredOperation>, now_ms: i64, retention_ms: u64) {
        let retention = i64::try_from(retention_ms).unwrap_or(i64::MAX);
        map.retain(|_, stored| {
            stored
                .finished_at_ms
                .is_none_or(|finished| now_ms.saturating_sub(finished) < retention)
        });
    }

    /// Register a new running operation and return its id.
    pub fn start(&self, action: &str) -> String {
        let sequence = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let id = format!("op-{sequence}");
        let now = self.now_ms();
        let mut map = self.lock();
        Self::prune(&mut map, now, self.retention_ms);
        map.insert(
            id.clone(),
            StoredOperation {
                operation: Operation::new(id.clone(), action),
                finished_at_ms: None,
            },
        );
        id
    }

    /// Record one step of an operation.
    pub fn step(&self, id: &str, message: &str, percent: Option<u32>) {
        if let Some(stored) = self.lock().get_mut(id) {
            stored.operation.push_step(message, percent);
        }
    }

    /// Finish an operation successfully.
    pub fn succeed(&self, id: &str, data: Value) {
        let now = self.now_ms();
        if let Some(stored) = self.lock().get_mut(id) {
            stored.operation.succeed(data);
            stored.finished_at_ms = Some(now);
        }
    }

    /// Finish an operation with a failure.
    pub fn fail(&self, id: &str, error: ActionError) {
        let now = self.now_ms();
        if let Some(stored) = self.lock().get_mut(id) {
            stored.operation.fail(error);
            stored.finished_at_ms = Some(now);
        }
    }

    /// Read one operation, refusing an unknown or expired id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the id is unknown or expired.
    pub fn get(&self, id: &str) -> Result<Operation, DomainError> {
        let now = self.now_ms();
        let mut map = self.lock();
        Self::prune(&mut map, now, self.retention_ms);
        map.get(id)
            .map(|stored| stored.operation.clone())
            .ok_or_else(|| DomainError::not_found("operation"))
    }

    /// Every operation currently held.
    #[must_use]
    pub fn list(&self) -> Vec<Operation> {
        let now = self.now_ms();
        let mut map = self.lock();
        Self::prune(&mut map, now, self.retention_ms);
        map.values()
            .map(|stored| stored.operation.clone())
            .collect()
    }
}

/// Turns a provider's provisioning progress into operation steps.
pub struct OperationSink {
    registry: Arc<OperationRegistry>,
    id: String,
}

impl OperationSink {
    /// Build a sink recording into `registry` for operation `id`.
    #[must_use]
    pub fn new(registry: Arc<OperationRegistry>, id: impl Into<String>) -> Self {
        Self {
            registry,
            id: id.into(),
        }
    }
}

#[async_trait]
impl ProgressSink for OperationSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.registry.step(&self.id, message, percent);
    }

    async fn succeeded(&mut self, _id: &ExternalId) {}

    async fn failed(&mut self, _error: &DomainError) {}
}

/// Turns a backup provider's progress into operation steps.
pub struct BackupOperationSink {
    registry: Arc<OperationRegistry>,
    id: String,
}

impl BackupOperationSink {
    /// Build a backup sink recording into `registry` for operation `id`.
    #[must_use]
    pub fn new(registry: Arc<OperationRegistry>, id: impl Into<String>) -> Self {
        Self {
            registry,
            id: id.into(),
        }
    }
}

#[async_trait]
impl BackupProgressSink for BackupOperationSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.registry.step(&self.id, message, percent);
    }
}
