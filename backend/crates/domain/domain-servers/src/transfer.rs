//! Server transfers between nodes.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferId};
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
