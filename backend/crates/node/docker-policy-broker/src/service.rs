//! The Docker policy broker service: validates each request against the
//! policy and forwards only allowed requests to the Docker transport.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::error::BrokerError;
use crate::policy::BrokerPolicy;
use crate::protocol::{DockerRequest, DockerResponse, validate_request};

/// The transport that reaches the Docker daemon.
///
/// The production implementation talks HTTP over the Docker Unix socket; tests
/// substitute a recording fake. The broker only calls it after a request has
/// passed endpoint and policy validation.
#[async_trait]
pub trait DockerTransport: Send + Sync {
    /// Forward one validated Docker request.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Unavailable`] when the daemon cannot be reached
    /// and [`BrokerError::Protocol`] when its answer cannot be parsed.
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<DockerResponse, BrokerError>;
}

/// What daemon access the deployment grants the Docker policy broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The Docker Unix socket only, never the Docker state directory.
    DockerSocketOnly,
}

/// How the broker exposes its operations to the game executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcTransport {
    /// A private Unix socket with a node-local token.
    UnixSocketOnly,
}

/// The network namespace the broker runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// No host network and no TCP listener.
    None,
}

/// A Linux capability the broker holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {}

/// The user the broker runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum User {
    /// A dedicated daemon-access user, not shared with the agent.
    DedicatedDaemonAccess,
}

/// What the deployment must grant the Docker policy broker.
///
/// The broker holds the Docker Unix socket and nothing else: no host network,
/// no Linux capabilities, and only a private Unix socket for callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerRequirements {
    /// The daemon access granted to the broker.
    pub access: Access,
    /// How callers reach the broker.
    pub ipc: IpcTransport,
    /// The network namespace the broker runs in.
    pub network: NetworkMode,
    /// The complete capability set granted to the broker.
    pub capabilities: &'static [Capability],
    /// The user the broker runs as.
    pub user: User,
}

/// The requirements the Docker policy broker declares to its deployment.
pub const REQUIREMENTS: BrokerRequirements = BrokerRequirements {
    access: Access::DockerSocketOnly,
    ipc: IpcTransport::UnixSocketOnly,
    network: NetworkMode::None,
    capabilities: &[],
    user: User::DedicatedDaemonAccess,
};

/// The Docker policy broker: policy validation in front of a Docker transport.
pub struct DockerPolicyBroker {
    policy: BrokerPolicy,
    transport: Arc<dyn DockerTransport>,
}

impl DockerPolicyBroker {
    /// Build a broker over a validated policy and its Docker transport.
    #[must_use]
    pub fn new(policy: BrokerPolicy, transport: Arc<dyn DockerTransport>) -> Self {
        Self { policy, transport }
    }

    /// The policy every request is validated against.
    #[must_use]
    pub fn policy(&self) -> &BrokerPolicy {
        &self.policy
    }

    /// Validate a request and forward it only when it is allowed.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] or [`BrokerError::Malformed`] without
    /// contacting the transport, or the transport's own failure when the
    /// validated request is forwarded.
    pub async fn handle(&self, request: DockerRequest) -> Result<DockerResponse, BrokerError> {
        let validated = validate_request(&self.policy, &request)?;
        self.transport
            .request(&validated.method, &validated.path, validated.body)
            .await
    }
}
