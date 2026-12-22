//! Desired node resource definitions and the reconciliation port.
//!
//! The agent compares the desired storage pools, networks and profiles with
//! what the node holds, creates what is missing, updates what differs, leaves
//! what matches, and reports a provider refusal with its reason.

use std::collections::BTreeMap;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

/// One desired storage pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolDefinition {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's device-level source, when it has one.
    pub source: Option<String>,
    /// Pool configuration keys and values.
    pub configuration: BTreeMap<String, String>,
}

/// One desired network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkDefinition {
    /// The network name.
    pub name: String,
    /// Network configuration keys and values.
    pub configuration: BTreeMap<String, String>,
}

/// One desired profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDefinition {
    /// The profile name.
    pub name: String,
    /// Profile configuration keys and values.
    pub config: BTreeMap<String, String>,
    /// Devices keyed by device name, each with its settings.
    pub devices: BTreeMap<String, BTreeMap<String, String>>,
}

/// The desired node resources the agent reconciles.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DesiredIncusConfig {
    /// Desired storage pools.
    pub pools: Vec<PoolDefinition>,
    /// Desired networks.
    pub networks: Vec<NetworkDefinition>,
    /// Desired profiles.
    pub profiles: Vec<ProfileDefinition>,
}

/// What a reconciliation did to each resource.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileReport {
    /// Resources created, as `<kind>/<name>`.
    pub created: Vec<String>,
    /// Resources updated, as `<kind>/<name>`.
    pub updated: Vec<String>,
    /// Resources left untouched, as `<kind>/<name>`.
    pub unchanged: Vec<String>,
}

/// A provider that reconciles the node's desired resources.
#[async_trait]
pub trait ConfigReconciler: Send + Sync {
    /// Whether the provider serves reconciliation.
    fn supports_reconcile(&self) -> bool {
        false
    }

    /// Create, update or leave each desired resource.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// reconciliation, or the provider's refusal with its reason.
    async fn reconcile(
        &self,
        _desired: &DesiredIncusConfig,
    ) -> Result<ReconcileReport, DomainError> {
        Err(DomainError::unsupported("configuration reconcile"))
    }
}
