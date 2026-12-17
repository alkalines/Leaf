//! Network operations: firewall rules, VPC subnets and tunnels, DHCP rebuild,
//! bandwidth metering and speed caps.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::ExternalId;

/// One firewall rule as the panel sends it to the node.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FirewallRuleSpec {
    /// `allow` or `deny`.
    pub action: String,
    /// `tcp`, `udp`, `icmp`, or `any`.
    pub protocol: String,
    /// Source address or CIDR.
    pub source: String,
    /// Destination address or CIDR.
    pub destination: String,
    /// Port or port range (`22`, `8000-8100`, `any`).
    pub ports: String,
}

/// A VPC subnet configuration pushed to a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpcSubnetConfig {
    /// The subnet identifier.
    pub subnet_id: String,
    /// The subnet CIDR.
    pub cidr: String,
    /// The gateway address.
    pub gateway: String,
    /// Whether DHCP is enabled.
    pub dhcp: bool,
}

/// A VPC tunnel configuration pushed to a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpcTunnelConfig {
    /// The peering identifier.
    pub peering_id: String,
    /// The local VPC identifier.
    pub local_vpc: String,
    /// The remote VPC identifier.
    pub remote_vpc: String,
    /// The tunnel endpoint.
    pub endpoint: String,
}

/// Bandwidth counters for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BandwidthUsage {
    /// Bytes received.
    pub rx_bytes: u64,
    /// Bytes transmitted.
    pub tx_bytes: u64,
}

/// Network operations a provider may serve.
#[async_trait]
pub trait NetworkProvider: Send + Sync {
    /// Whether this provider serves network operations.
    fn supports_network(&self) -> bool {
        false
    }

    /// Apply firewall rules to an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// firewalls, or the provider's own failure.
    async fn apply_firewall(
        &self,
        _id: &ExternalId,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall apply"))
    }

    /// Remove the firewall rules from an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// firewalls, or the provider's own failure.
    async fn remove_firewall(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall remove"))
    }

    /// Configure a VPC subnet on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// VPC networking, or the provider's own failure.
    async fn configure_vpc_subnet(&self, _config: &VpcSubnetConfig) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc subnet"))
    }

    /// Configure a VPC tunnel on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// VPC networking, or the provider's own failure.
    async fn configure_vpc_tunnel(&self, _config: &VpcTunnelConfig) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc tunnel"))
    }

    /// Rebuild the node's DHCP configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// DHCP, or the provider's own failure.
    async fn rebuild_dhcp(&self, _network: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("dhcp rebuild"))
    }

    /// Read one instance's bandwidth counters.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// bandwidth metering, or the provider's own failure.
    async fn bandwidth_usage(&self, _id: &ExternalId) -> Result<BandwidthUsage, DomainError> {
        Err(DomainError::unsupported("bandwidth metering"))
    }

    /// Apply upload and download speed caps to an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// speed caps, or the provider's own failure.
    async fn apply_speed_caps(
        &self,
        _id: &ExternalId,
        _upload_kbps: u64,
        _download_kbps: u64,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("speed caps"))
    }
}

/// Run the [`NetworkProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_network_contract(build: impl Fn() -> Arc<dyn NetworkProvider>) {
    let provider = build();

    if !provider.supports_network() {
        let error = provider
            .apply_firewall(
                &ExternalId::new("missing"),
                &[FirewallRuleSpec {
                    action: "allow".to_owned(),
                    protocol: "tcp".to_owned(),
                    source: "0.0.0.0/0".to_owned(),
                    destination: "0.0.0.0/0".to_owned(),
                    ports: "22".to_owned(),
                }],
            )
            .await
            .expect_err("an unsupported provider refuses firewall rules");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }
}
