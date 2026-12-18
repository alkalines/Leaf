//! The port for storing generated backup archives on the panel host.

use async_trait::async_trait;

use crate::error::DomainError;

/// Writes generated backup archives and reports where each landed.
#[async_trait]
pub trait BackupArchiveStore: Send + Sync {
    /// Write `bytes` under `name` and return the archive location.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn store(&self, name: &str, bytes: &[u8]) -> Result<String, DomainError>;
}
