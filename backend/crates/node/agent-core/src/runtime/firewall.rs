//! Node-level instance firewall and dynamic mapping operations.

use leaf_kernel::error::DomainError;
use std::net::Ipv4Addr;
use std::sync::Arc;

use crate::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget,
};
use crate::network::FirewallRuleSpec;
use crate::runtime::NodeRuntime;

/// Node-level instance firewall operations.
pub struct Firewall {
    runtime: NodeRuntime,
}

impl Firewall {
    pub(crate) fn new(runtime: NodeRuntime) -> Self {
        Self { runtime }
    }

    fn provider(&self) -> Result<&Arc<dyn InstanceFirewallProvider>, DomainError> {
        self.runtime
            .firewall_provider()
            .ok_or_else(|| DomainError::unsupported("instance firewall"))
    }

    /// Enable filtering for an instance and replace its rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn apply(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        self.provider()?.apply_rules(target, rules).await
    }

    /// Put an instance in bypass mode and clear its rules and mappings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn bypass(&self, provider_id: &str) -> Result<(), DomainError> {
        self.provider()?.bypass(provider_id).await
    }

    /// Remove an instance's firewall state when the instance is deleted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn remove(&self, provider_id: &str) -> Result<(), DomainError> {
        self.provider()?.remove_instance(provider_id).await
    }

    /// Read one instance's firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn state(&self, provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        self.provider()?.state(provider_id).await
    }

    /// Add or replace a dynamic mapping for an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn add_dynamic_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.provider()?.add_mapping(provider_id, request).await
    }

    /// Remove a dynamic mapping by protocol and public port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn remove_dynamic_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        self.provider()?
            .remove_mapping(provider_id, protocol, public_port)
            .await
    }

    /// Find the instance whose private address is `private_ip`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no firewall is attached, or
    /// the firewall's own failure.
    pub async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        self.provider()?.find_instance(private_ip).await
    }
}
