//! Exporting an instance for transfer to another node and importing it on the
//! receiving node.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::{ExternalId, ProgressSink};

/// Where an exported instance is going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRequest {
    /// The destination node.
    pub target_node: String,
    /// Allocations reserved for the instance on the destination.
    pub allocations: Vec<String>,
}

/// Where an imported instance came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRequest {
    /// The node the instance left.
    pub source_node: String,
    /// The node the instance moves to.
    pub target_node: String,
    /// Allocations reserved for the instance on the destination.
    pub allocations: Vec<String>,
}

/// Transfer operations a provider may serve.
#[async_trait]
pub trait TransferProvider: Send + Sync {
    /// Whether this provider serves instance transfers.
    fn supports_transfers(&self) -> bool {
        false
    }

    /// Export an instance as an archive, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// transfers, or the provider's own failure.
    async fn export_instance(
        &self,
        _id: &ExternalId,
        _request: ExportRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        Err(DomainError::unsupported("transfer export"))
    }

    /// Import an exported archive as an instance, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// transfers, or the provider's own failure.
    async fn import_instance(
        &self,
        _id: &ExternalId,
        _request: ImportRequest,
        _archive: &[u8],
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("transfer import"))
    }
}
