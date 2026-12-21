//! Instance export and import operations.

use leaf_kernel::error::DomainError;

use crate::provider::ProgressSink;
use crate::runtime::{InstanceRef, NodeRuntime};
use crate::transfer::{ExportRequest, ImportRequest};

/// Instance export and import operations.
pub struct Transfers {
    runtime: NodeRuntime,
}

impl Transfers {
    pub(crate) fn new(runtime: NodeRuntime) -> Self {
        Self { runtime }
    }

    /// Export an instance as an archive, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks transfer support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn export(
        &self,
        instance: InstanceRef,
        request: ExportRequest,
        progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.transfer()?;
        provider
            .export_instance(instance.id(), request, progress)
            .await
    }

    /// Import an exported archive as an instance, reporting progress.
    ///
    /// The instance does not exist on this node yet, so the ownership check is
    /// the provider serving the reference's kind; a status probe would always
    /// fail before the import created it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks transfer support, or the provider's failure.
    pub async fn import(
        &self,
        instance: InstanceRef,
        request: ImportRequest,
        archive: &[u8],
        progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.entry_for_kind(instance.kind())?;
        let provider = entry.transfer()?;
        provider
            .import_instance(instance.id(), request, archive, progress)
            .await
    }
}
