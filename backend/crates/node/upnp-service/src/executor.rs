//! The firewall executor backend: typed mapping-only IPC over the executor's
//! Unix socket.

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::firewall::{DynamicMapping, DynamicMappingRequest, InstanceFirewallState};
use async_trait::async_trait;
use firewall_executor::{DesiredMapping, ExecutorClient, ExecutorError, ExecutorToken};
use leaf_kernel::error::DomainError;

use crate::backend::MappingBackend;

/// Sends mapping-only operations to the firewall executor over its Unix socket.
///
/// Every call opens a token-authenticated connection and sends one typed
/// request: no rule apply, no bypass, and no raw script ever leaves this
/// backend. An unreachable executor, a rejected token, or a refused request
/// surfaces as a structured [`DomainError`] naming the socket path.
pub struct FirewallExecutorBackend {
    socket_path: PathBuf,
    token: Arc<ExecutorToken>,
}

impl FirewallExecutorBackend {
    /// Build a backend that reaches the executor at `socket_path`.
    #[must_use]
    pub fn new(socket_path: PathBuf, token: Arc<ExecutorToken>) -> Self {
        Self { socket_path, token }
    }

    /// The executor socket this backend reaches.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    async fn connect(&self) -> Result<ExecutorClient, DomainError> {
        ExecutorClient::connect(&self.socket_path, Arc::clone(&self.token))
            .await
            .map_err(|error| self.map_error(error))
    }

    fn map_error(&self, error: ExecutorError) -> DomainError {
        match error {
            ExecutorError::Validation { field, reason } => {
                DomainError::validation("mapping", format!("{field}: {reason}"))
            }
            ExecutorError::NotFound { .. } => DomainError::not_found("firewall mapping"),
            ExecutorError::Conflict { message } => DomainError::conflict(message),
            ExecutorError::Rejected { message } => DomainError::not_acceptable(message),
            other => DomainError::unavailable(format!(
                "firewall executor at {}: {other}",
                self.socket_path.display()
            )),
        }
    }
}

#[async_trait]
impl MappingBackend for FirewallExecutorBackend {
    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        let mut client = self.connect().await?;
        client
            .find_instance(private_ip)
            .await
            .map_err(|error| self.map_error(error))
    }

    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        let mapping = DesiredMapping {
            protocol: request.protocol.clone(),
            public_port: request.public_port,
            private_port: request.private_port,
            ttl_seconds: request.ttl_seconds,
            description: request.description.clone(),
        };
        let mut client = self.connect().await?;
        client
            .add_mapping(provider_id, mapping)
            .await
            .map_err(|error| self.map_error(error))
    }

    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        let mut client = self.connect().await?;
        client
            .remove_mapping(provider_id, protocol, public_port)
            .await
            .map_err(|error| self.map_error(error))
    }
}
