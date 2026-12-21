//! The node runtime facade: typed operation groups over the provider registry.
//!
//! Every instance call carries an [`InstanceRef`] (kind plus provider id) and
//! resolves the provider serving that kind before checking local ownership.
//! There is no generic execute-by-string operation; callers pick a typed group
//! and method.

use std::collections::BTreeMap;
use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::capabilities::{
    CapabilityOperation, CapabilityScope, CapabilitySnapshot, CapabilityState, NoReadiness,
    ReadinessSource,
};
use crate::firewall::InstanceFirewallProvider;
use crate::kind::InstanceKind;
use crate::provider::ExternalId;
use crate::registry::{Entry, ProviderRegistry};
use crate::state::InstanceState;

mod firewall;
mod instances;
mod resources;
mod system;
mod transfers;

pub use firewall::Firewall;
pub use instances::Instances;
pub use resources::Resources;
pub use system::System;
pub use transfers::Transfers;

#[cfg(test)]
mod tests;

/// The kind and provider id of one instance on a node.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceRef {
    kind: InstanceKind,
    id: ExternalId,
}

impl InstanceRef {
    /// Build a reference, refusing a blank provider id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `id` is empty or whitespace.
    pub fn new(kind: InstanceKind, id: ExternalId) -> Result<Self, DomainError> {
        if id.as_str().trim().is_empty() {
            return Err(DomainError::validation(
                "id",
                "instance id must not be blank",
            ));
        }
        Ok(Self { kind, id })
    }

    /// The instance kind.
    #[must_use]
    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// The provider's identifier for the instance.
    #[must_use]
    pub fn id(&self) -> &ExternalId {
        &self.id
    }

    /// Consume the reference for its provider id.
    #[must_use]
    pub fn into_id(self) -> ExternalId {
        self.id
    }
}

/// The node runtime facade over the provider registry.
///
/// Operations are grouped by responsibility and every instance call carries
/// its kind and provider id. There is no generic execute-by-string operation:
///
/// ```compile_fail
/// use agent_core::NodeRuntime;
/// fn probe(runtime: &NodeRuntime) {
///     runtime.execute("power", "payload");
/// }
/// ```
///
/// ```compile_fail
/// use agent_core::NodeRuntime;
/// fn probe(runtime: &NodeRuntime) {
///     runtime.call("power", "payload");
/// }
/// ```
///
/// ```compile_fail
/// use agent_core::NodeRuntime;
/// fn probe(runtime: &NodeRuntime) {
///     runtime.dispatch_by_name("power", "payload");
/// }
/// ```
#[derive(Clone)]
pub struct NodeRuntime {
    registry: Arc<ProviderRegistry>,
    firewall: Option<Arc<dyn InstanceFirewallProvider>>,
    readiness: Arc<dyn ReadinessSource>,
}

impl NodeRuntime {
    /// Build a runtime over a registry with no firewall and no readiness
    /// overlay.
    #[must_use]
    pub fn new(registry: Arc<ProviderRegistry>) -> Self {
        Self {
            registry,
            firewall: None,
            readiness: Arc::new(NoReadiness),
        }
    }

    /// Attach the node-level instance firewall.
    #[must_use]
    pub fn with_firewall(mut self, firewall: Arc<dyn InstanceFirewallProvider>) -> Self {
        self.firewall = Some(firewall);
        self
    }

    /// Replace the live readiness overlay.
    #[must_use]
    pub fn with_readiness(mut self, readiness: Arc<dyn ReadinessSource>) -> Self {
        self.readiness = readiness;
        self
    }

    /// Instance lifecycle operations.
    #[must_use]
    pub fn instances(&self) -> Instances {
        Instances::new(self.clone())
    }

    /// Media, storage, and lifecycle operations.
    #[must_use]
    pub fn resources(&self) -> Resources {
        Resources::new(self.clone())
    }

    /// Node-level instance firewall and dynamic mapping operations.
    #[must_use]
    pub fn firewall(&self) -> Firewall {
        Firewall::new(self.clone())
    }

    /// Provider inventory and capability snapshot.
    #[must_use]
    pub fn system(&self) -> System {
        System::new(self.clone())
    }

    /// Instance export and import operations.
    #[must_use]
    pub fn transfers(&self) -> Transfers {
        Transfers::new(self.clone())
    }

    /// The node's capability snapshot, keyed by scope and operation.
    #[must_use]
    pub fn capabilities(&self) -> CapabilitySnapshot {
        let mut entries = BTreeMap::new();
        for scope in CapabilityScope::all() {
            for operation in CapabilityOperation::all() {
                entries.insert((scope, operation), self.capability_state(scope, operation));
            }
        }
        CapabilitySnapshot::from_entries(entries)
    }

    fn capability_state(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> CapabilityState {
        match scope {
            CapabilityScope::Node => self.node_capability(scope, operation),
            CapabilityScope::Instance(kind) => self.instance_capability(kind, operation),
        }
    }

    fn node_capability(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> CapabilityState {
        match operation {
            CapabilityOperation::Firewall | CapabilityOperation::DynamicMapping => {
                if self.firewall.is_none() {
                    CapabilityState::Unavailable {
                        reason: "no firewall provider is attached".to_owned(),
                    }
                } else {
                    self.readiness_state(scope, operation)
                }
            }
            CapabilityOperation::SystemInfo | CapabilityOperation::Diagnostics => {
                self.readiness_state(scope, operation)
            }
            _ => CapabilityState::Unsupported,
        }
    }

    fn instance_capability(
        &self,
        kind: InstanceKind,
        operation: CapabilityOperation,
    ) -> CapabilityState {
        if !self.registry.supports_instance_operation(kind, operation) {
            return CapabilityState::Unsupported;
        }
        self.readiness_state(CapabilityScope::Instance(kind), operation)
    }

    fn readiness_state(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> CapabilityState {
        match self.readiness.unavailability(&scope, operation) {
            Some(reason) => CapabilityState::Unavailable { reason },
            None => CapabilityState::Ready,
        }
    }

    pub(crate) fn registry(&self) -> &Arc<ProviderRegistry> {
        &self.registry
    }

    pub(crate) fn firewall_provider(&self) -> Option<&Arc<dyn InstanceFirewallProvider>> {
        self.firewall.as_ref()
    }

    /// Resolve the provider serving a kind, or refuse the kind by name.
    pub(crate) fn entry_for_kind(&self, kind: InstanceKind) -> Result<Arc<Entry>, DomainError> {
        self.registry
            .entry_for_kind(kind)
            .ok_or_else(|| DomainError::unsupported(format!("instance kind {kind}")))
    }

    /// Resolve the provider serving the reference's kind and check that it owns
    /// the id. Never probes a different kind's provider.
    pub(crate) async fn resolve(&self, reference: &InstanceRef) -> Result<Arc<Entry>, DomainError> {
        self.resolve_with_status(reference)
            .await
            .map(|(entry, _)| entry)
    }

    /// Resolve the provider serving the reference's kind and return the state
    /// the ownership probe read, so `status` needs one provider call.
    pub(crate) async fn resolve_with_status(
        &self,
        reference: &InstanceRef,
    ) -> Result<(Arc<Entry>, InstanceState), DomainError> {
        let entry = self.entry_for_kind(reference.kind())?;
        let state = entry
            .instance()
            .status(reference.id())
            .await
            .map_err(|_| DomainError::not_found("instance"))?;
        Ok((entry, state))
    }
}
