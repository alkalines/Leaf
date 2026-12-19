//! Server transfers between nodes.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferBatchId, TransferId};
use serde::{Deserialize, Serialize};

/// The state of one server transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    /// Queued or waiting for the old node.
    InProgress,
    /// The new node reported success.
    Successful,
    /// Either node reported failure.
    Failed,
    /// An administrator cancelled the transfer.
    Cancelled,
}

impl TransferStatus {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Successful => "successful",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One transfer of a server between nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    id: TransferId,
    server_id: ServerId,
    source_node: NodeId,
    target_node: NodeId,
    allocations: Vec<AllocationId>,
    backups: Vec<String>,
    status: TransferStatus,
    error: Option<String>,
    created_at: jiff::Timestamp,
    finished_at: Option<jiff::Timestamp>,
    #[serde(default)]
    dispatched_at: Option<jiff::Timestamp>,
}

impl Transfer {
    /// Build an in-progress transfer.
    #[must_use]
    pub fn new(
        id: TransferId,
        server_id: ServerId,
        source_node: NodeId,
        target_node: NodeId,
        allocations: Vec<AllocationId>,
        backups: Vec<String>,
        created_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            server_id,
            source_node,
            target_node,
            allocations,
            backups,
            status: TransferStatus::InProgress,
            error: None,
            created_at,
            finished_at: None,
            dispatched_at: None,
        }
    }

    /// The transfer id.
    #[must_use]
    pub fn id(&self) -> TransferId {
        self.id
    }
    /// The server being transferred.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }
    /// The node the server leaves.
    #[must_use]
    pub fn source_node(&self) -> NodeId {
        self.source_node
    }
    /// The node the server moves to.
    #[must_use]
    pub fn target_node(&self) -> NodeId {
        self.target_node
    }
    /// The target allocations reserved for the server.
    #[must_use]
    pub fn allocations(&self) -> &[AllocationId] {
        &self.allocations
    }
    /// The backup identifiers requested to move.
    #[must_use]
    pub fn backups(&self) -> &[String] {
        &self.backups
    }
    /// The current status.
    #[must_use]
    pub fn status(&self) -> TransferStatus {
        self.status
    }
    /// The failure reason, when failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    /// When the transfer started.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }
    /// When the transfer finished.
    #[must_use]
    pub fn finished_at(&self) -> Option<jiff::Timestamp> {
        self.finished_at
    }
    /// When the panel asked the node to start the transfer.
    #[must_use]
    pub fn dispatched_at(&self) -> Option<jiff::Timestamp> {
        self.dispatched_at
    }
    /// Whether the panel already asked the node to start the transfer.
    #[must_use]
    pub fn is_dispatched(&self) -> bool {
        self.dispatched_at.is_some()
    }
    /// Record that the panel asked the node to start the transfer.
    pub fn mark_dispatched(&mut self, at: jiff::Timestamp) {
        if self.is_active() {
            self.dispatched_at = Some(at);
        }
    }
    /// Whether the transfer is still running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == TransferStatus::InProgress
    }
    /// Mark the transfer successful.
    pub fn succeed(&mut self, at: jiff::Timestamp) {
        if self.is_active() {
            self.status = TransferStatus::Successful;
            self.finished_at = Some(at);
        }
    }
    /// Mark the transfer failed with a reason.
    pub fn fail(&mut self, reason: String, at: jiff::Timestamp) {
        if self.is_active() {
            self.status = TransferStatus::Failed;
            self.error = Some(reason);
            self.finished_at = Some(at);
        }
    }
    /// Mark the transfer cancelled.
    pub fn cancel(&mut self, at: jiff::Timestamp) {
        if self.is_active() {
            self.status = TransferStatus::Cancelled;
            self.finished_at = Some(at);
        }
    }
}

/// Storage for server transfers.
#[async_trait]
pub trait TransferRepository: Send + Sync {
    /// Store a new transfer.
    async fn create(&self, transfer: &Transfer) -> Result<(), DomainError>;
    /// Replace an existing transfer.
    async fn update(&self, transfer: &Transfer) -> Result<(), DomainError>;
    /// Find a transfer by id.
    async fn find_by_id(&self, id: TransferId) -> Result<Option<Transfer>, DomainError>;
    /// Find the active transfer for a server.
    async fn active_for_server(&self, server: ServerId) -> Result<Option<Transfer>, DomainError>;
    /// List every transfer.
    async fn list(&self) -> Result<Vec<Transfer>, DomainError>;
}

/// Storage for batch transfers and their items.
#[async_trait]
pub trait TransferBatchRepository: Send + Sync {
    /// Store a new batch and its items.
    async fn create(&self, batch: &TransferBatch) -> Result<(), DomainError>;
    /// Replace an existing batch and its items.
    async fn update(&self, batch: &TransferBatch) -> Result<(), DomainError>;
    /// Find a batch by id.
    async fn find_by_id(&self, id: TransferBatchId) -> Result<Option<TransferBatch>, DomainError>;
    /// List every batch.
    async fn list(&self) -> Result<Vec<TransferBatch>, DomainError>;
}

/// Run the [`TransferBatchRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_transfer_batch_contract(
    build: impl Fn() -> std::sync::Arc<dyn TransferBatchRepository>,
) {
    let repository = build();
    let id = TransferBatchId::new();
    let source = NodeId::new();
    let target = NodeId::new();
    let server = ServerId::new();
    let created = "2026-12-17T12:00:00Z"
        .parse()
        .expect("the contract instant is valid");
    let batch = TransferBatch::new(
        id,
        source,
        target,
        vec![BatchItem {
            server_id: server,
            status: BatchItemStatus::Queued,
            was_running: true,
            error: None,
            started_at: None,
            allocations: vec![leaf_kernel::id::AllocationId::new()],
            backups: vec!["backup-a".to_owned()],
        }],
        created,
    );
    repository.create(&batch).await.expect("creates the batch");
    let found = repository
        .find_by_id(id)
        .await
        .expect("finds the batch")
        .expect("the batch exists");
    assert_eq!(found, batch);

    let mut updated = found;
    updated.items_mut()[0].status = BatchItemStatus::Successful;
    updated.items_mut()[0].started_at = Some(created);
    updated.settle(created);
    repository
        .update(&updated)
        .await
        .expect("updates the batch");
    let reloaded = repository
        .find_by_id(id)
        .await
        .expect("finds the batch")
        .expect("the batch exists");
    assert_eq!(reloaded, updated);

    let listed = repository.list().await.expect("lists the batches");
    assert!(listed.iter().any(|batch| batch.id() == id));
    assert!(
        repository
            .find_by_id(TransferBatchId::new())
            .await
            .expect("finds nothing")
            .is_none()
    );
}
/// The status of one batch item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchItemStatus {
    /// Waiting for its turn.
    Queued,
    /// Stopping a running server before the transfer.
    Stopping,
    /// Transferring to the target node.
    Transferring,
    /// Moved successfully.
    Successful,
    /// Failed with a reason.
    Failed,
    /// Cancelled before completion.
    Cancelled,
}

impl BatchItemStatus {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Stopping => "stopping",
            Self::Transferring => "transferring",
            Self::Successful => "successful",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// The status of a batch transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchStatus {
    /// Still moving items.
    InProgress,
    /// Every item finished.
    Completed,
    /// Cancelled by an administrator.
    Cancelled,
}

impl BatchStatus {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One server in a batch transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchItem {
    /// The server being moved.
    pub server_id: ServerId,
    /// The item status.
    pub status: BatchItemStatus,
    /// Whether the server was running before the batch.
    pub was_running: bool,
    /// The failure reason, when failed.
    pub error: Option<String>,
    /// When the item started moving, for timeout accounting.
    #[serde(default)]
    pub started_at: Option<jiff::Timestamp>,
    /// The target allocations reserved for the server.
    #[serde(default)]
    pub allocations: Vec<AllocationId>,
    /// The backup identifiers chosen to move with the server.
    #[serde(default)]
    pub backups: Vec<String>,
}

/// A batch transfer of several servers between two nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferBatch {
    id: TransferBatchId,
    source_node: NodeId,
    target_node: NodeId,
    items: Vec<BatchItem>,
    status: BatchStatus,
    created_at: jiff::Timestamp,
    finished_at: Option<jiff::Timestamp>,
}

impl TransferBatch {
    /// Build an in-progress batch.
    #[must_use]
    pub fn new(
        id: TransferBatchId,
        source_node: NodeId,
        target_node: NodeId,
        items: Vec<BatchItem>,
        created_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            source_node,
            target_node,
            items,
            status: BatchStatus::InProgress,
            created_at,
            finished_at: None,
        }
    }
    /// Rebuild a batch from storage.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the finished timestamp disagrees
    /// with the batch status.
    pub fn restore(
        id: TransferBatchId,
        source_node: NodeId,
        target_node: NodeId,
        items: Vec<BatchItem>,
        status: BatchStatus,
        created_at: jiff::Timestamp,
        finished_at: Option<jiff::Timestamp>,
    ) -> Result<Self, DomainError> {
        if status == BatchStatus::InProgress && finished_at.is_some() {
            return Err(DomainError::validation(
                "finished_at",
                "an in-progress batch has no finish time",
            ));
        }
        if status != BatchStatus::InProgress && finished_at.is_none() {
            return Err(DomainError::validation(
                "finished_at",
                "a finished batch needs a finish time",
            ));
        }
        Ok(Self {
            id,
            source_node,
            target_node,
            items,
            status,
            created_at,
            finished_at,
        })
    }
    /// The batch id.
    #[must_use]
    pub fn id(&self) -> TransferBatchId {
        self.id
    }
    /// The source node.
    #[must_use]
    pub fn source_node(&self) -> NodeId {
        self.source_node
    }
    /// The target node.
    #[must_use]
    pub fn target_node(&self) -> NodeId {
        self.target_node
    }
    /// The batch items.
    #[must_use]
    pub fn items(&self) -> &[BatchItem] {
        &self.items
    }
    /// Mutable access to the items.
    pub fn items_mut(&mut self) -> &mut [BatchItem] {
        &mut self.items
    }
    /// The batch status.
    #[must_use]
    pub fn status(&self) -> BatchStatus {
        self.status
    }
    /// When the batch started.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }
    /// When the batch finished.
    #[must_use]
    pub fn finished_at(&self) -> Option<jiff::Timestamp> {
        self.finished_at
    }
    /// Whether the batch is still running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == BatchStatus::InProgress
    }
    /// Mark the batch completed when no item is still active.
    pub fn settle(&mut self, at: jiff::Timestamp) {
        if self.items.iter().all(|item| {
            !matches!(
                item.status,
                BatchItemStatus::Queued | BatchItemStatus::Stopping | BatchItemStatus::Transferring
            )
        }) {
            self.status = BatchStatus::Completed;
            self.finished_at = Some(at);
        }
    }
    /// Cancel the batch and its unfinished items.
    pub fn cancel(&mut self, at: jiff::Timestamp) {
        for item in &mut self.items {
            if matches!(
                item.status,
                BatchItemStatus::Queued | BatchItemStatus::Stopping | BatchItemStatus::Transferring
            ) {
                item.status = BatchItemStatus::Cancelled;
            }
        }
        self.status = BatchStatus::Cancelled;
        self.finished_at = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::run_transfer_batch_contract;

    #[tokio::test]
    async fn in_memory_transfer_batch_repository_honours_the_contract() {
        run_transfer_batch_contract(|| {
            Arc::new(crate::fakes::InMemoryTransferBatchRepository::default())
        })
        .await;
    }
}
