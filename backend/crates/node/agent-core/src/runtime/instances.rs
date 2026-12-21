//! Instance lifecycle operations routed by kind and checked for ownership.

use leaf_kernel::error::DomainError;

use crate::capabilities::CapabilityOperation;
use crate::provider::{ConsoleSession, ExternalId, PowerAction, ProgressSink};
use crate::runtime::{InstanceRef, NodeRuntime};
use crate::spec::InstanceSpec;
use crate::state::InstanceState;
use crate::stats::InstanceStats;

/// Instance lifecycle operations.
pub struct Instances {
    runtime: NodeRuntime,
}

impl Instances {
    pub(crate) fn new(runtime: NodeRuntime) -> Self {
        Self { runtime }
    }

    /// Provision an instance of the spec's kind, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the spec's
    /// kind, or the provider's own failure.
    pub async fn create(
        &self,
        spec: InstanceSpec,
        progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let entry = self.runtime.entry_for_kind(spec.kind())?;
        require_operation(&entry, CapabilityOperation::InstanceCreate)?;
        entry.instance().create(spec, progress).await
    }

    /// Remove an instance after checking that its kind's provider owns it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] for a kind with no provider,
    /// [`DomainError::NotFound`] when the kind's provider does not own the id,
    /// or the provider's own failure.
    pub async fn delete(&self, instance: InstanceRef) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        require_operation(&entry, CapabilityOperation::InstanceDelete)?;
        entry.instance().delete(instance.id()).await
    }

    /// Apply a power action after checking local ownership.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] for a kind with no provider,
    /// [`DomainError::NotFound`] when the kind's provider does not own the id,
    /// or the provider's own failure.
    pub async fn power(
        &self,
        instance: InstanceRef,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        require_operation(&entry, CapabilityOperation::InstancePower)?;
        entry.instance().power(instance.id(), action).await
    }

    /// Read the instance's current state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] for a kind with no provider or
    /// [`DomainError::NotFound`] when the kind's provider does not own the id.
    pub async fn status(&self, instance: InstanceRef) -> Result<InstanceState, DomainError> {
        let (entry, state) = self.runtime.resolve_with_status(&instance).await?;
        require_operation(&entry, CapabilityOperation::InstanceStatus)?;
        Ok(state)
    }

    /// Read the instance's resource usage once.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] for a kind with no provider,
    /// [`DomainError::NotFound`] when the kind's provider does not own the id,
    /// or the provider's own failure.
    pub async fn stats(&self, instance: InstanceRef) -> Result<InstanceStats, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        require_operation(&entry, CapabilityOperation::InstanceStats)?;
        entry.instance().stats(instance.id()).await
    }

    /// Attach a console after checking local ownership.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] for a kind with no provider,
    /// [`DomainError::NotFound`] when the kind's provider does not own the id,
    /// or the provider's own failure.
    pub async fn console(&self, instance: InstanceRef) -> Result<ConsoleSession, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        require_operation(&entry, CapabilityOperation::Console)?;
        entry.instance().console(instance.id()).await
    }
}

/// Refuse an operation the provider's declaration leaves out.
fn require_operation(
    entry: &crate::registry::Entry,
    operation: CapabilityOperation,
) -> Result<(), DomainError> {
    if entry.supports(operation) {
        Ok(())
    } else {
        Err(DomainError::unsupported(operation.as_str()))
    }
}
