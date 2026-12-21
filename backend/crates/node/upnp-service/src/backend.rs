//! The mapping-only port the `UPnP` responder uses and its firewall adapter.

use std::net::Ipv4Addr;
use std::sync::Arc;

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget,
};
use agent_core::network::FirewallRuleSpec;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;

/// The mapping-only port the `UPnP` responder uses.
///
/// The responder resolves a source address to its instance and adds or
/// removes dynamic mappings. It never applies rules, bypasses filtering, or
/// sends raw firewall scripts; the production backend sends typed mapping
/// requests to the firewall executor over its Unix socket.
#[async_trait]
pub trait MappingBackend: Send + Sync {
    /// Find the instance that owns `private_ip` on a host-side interface.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the backend cannot answer.
    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError>;

    /// Add or replace a dynamic mapping for an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid mapping,
    /// [`DomainError::NotFound`] for an unknown instance, and
    /// [`DomainError::Unavailable`] when the backend cannot apply it.
    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError>;

    /// Remove a dynamic mapping by protocol and public port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mapping is absent and
    /// [`DomainError::Unavailable`] when the backend cannot apply it.
    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError>;
}

/// Adapts a [`MappingBackend`] to the firewall port the `UPnP` gateway reads.
///
/// The gateway only resolves the source instance and adds or removes dynamic
/// mappings; every other firewall operation is refused so the responder never
/// holds rule or bypass authority.
pub(crate) struct BackendFirewall {
    backend: Arc<dyn MappingBackend>,
}

impl BackendFirewall {
    pub(crate) fn new(backend: Arc<dyn MappingBackend>) -> Self {
        Self { backend }
    }
}

#[async_trait]
impl InstanceFirewallProvider for BackendFirewall {
    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        self.backend.find_instance(private_ip).await
    }

    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.backend.add_mapping(provider_id, request).await
    }

    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        self.backend
            .remove_mapping(provider_id, protocol, public_port)
            .await
    }

    async fn apply_rules(
        &self,
        _target: &InstanceFirewallTarget,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("apply_rules"))
    }

    async fn bypass(&self, _provider_id: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("bypass"))
    }

    async fn state(&self, _provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        Err(DomainError::unsupported("state"))
    }

    async fn remove_instance(&self, _provider_id: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("remove_instance"))
    }
}
