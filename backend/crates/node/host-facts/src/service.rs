//! The host facts service: read-only selected host facts behind private IPC.

use std::sync::Arc;

use crate::error::HostFactsError;
use crate::facts::{HostFacts, HostFactsSource};

/// The user the host facts service runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum User {
    /// A read-only user with no write access to host state.
    ReadOnly,
}

/// The host data the service may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Selected host metrics and addresses only.
    SelectedHostFacts,
}

/// The network namespace the service runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// The host network namespace, to read the host addresses.
    HostNamespace,
}

/// How callers reach the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcTransport {
    /// A private Unix socket with a node-local token.
    UnixSocketOnly,
}

/// Whether the service opens a TCP listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listener {
    /// The service opens no TCP listener at all.
    None,
}

/// A Linux capability the service holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {}

/// What the deployment must grant the host facts service.
///
/// The service reads selected host metrics and addresses as a read-only user
/// in the host network namespace, answers only over a private Unix socket, and
/// holds no Linux capabilities and no TCP listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostFactsRequirements {
    /// The user the service runs as.
    pub user: User,
    /// The host data the service may read.
    pub access: Access,
    /// The network namespace the service runs in.
    pub network: NetworkMode,
    /// How callers reach the service.
    pub ipc: IpcTransport,
    /// Whether the service opens a TCP listener.
    pub listener: Listener,
    /// The complete capability set granted to the service.
    pub capabilities: &'static [Capability],
}

/// The requirements the host facts service declares to its deployment.
pub const REQUIREMENTS: HostFactsRequirements = HostFactsRequirements {
    user: User::ReadOnly,
    access: Access::SelectedHostFacts,
    network: NetworkMode::HostNamespace,
    ipc: IpcTransport::UnixSocketOnly,
    listener: Listener::None,
    capabilities: &[],
};

/// The host facts service over a read-only source.
pub struct HostFactsService {
    source: Arc<dyn HostFactsSource>,
}

impl HostFactsService {
    /// Build the service over a host facts source.
    #[must_use]
    pub fn new(source: Arc<dyn HostFactsSource>) -> Self {
        Self { source }
    }

    /// The deployment requirements the service declares.
    #[must_use]
    pub const fn capabilities(&self) -> HostFactsRequirements {
        REQUIREMENTS
    }

    /// Read the selected host facts from the source.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unavailable`] when the source cannot read the
    /// host. A source failure never yields stale or zeroed facts.
    pub async fn facts(&self) -> Result<HostFacts, HostFactsError> {
        match self.source.facts().await {
            Ok(facts) => Ok(facts),
            Err(error @ HostFactsError::Unavailable { .. }) => Err(error),
            Err(other) => Err(HostFactsError::Unavailable {
                reason: other.to_string(),
            }),
        }
    }
}
