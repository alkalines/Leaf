//! The `UPnP` service: listener lifecycle, mapping delegation, and requirements.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use agent_core::firewall::{DynamicMapping, DynamicMappingRequest};
use leaf_kernel::error::DomainError;
use upnp_igd::{RunningServer, UpnpGateway};

use crate::backend::{BackendFirewall, MappingBackend};
use crate::config::UpnpServiceConfig;
use crate::executor::FirewallExecutorBackend;

/// The user the `UPnP` service runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum User {
    /// A separate non-root service, not shared with the agent.
    SeparateUnprivileged,
}

/// How the service reaches the firewall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Mapping-only IPC through the firewall executor.
    MappingOnlyIpc,
}

/// Which interfaces the service may bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkBinding {
    /// Host-side instance interfaces (or loopback in tests) only.
    HostInstanceInterfacesOnly,
}

/// Which host daemons the service may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonAccess {
    /// No nft, Docker, or Incus access.
    None,
}

/// A Linux capability the service holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {}

/// What the deployment must grant the `UPnP` service.
///
/// The service runs as a separate unprivileged user, binds only host-side
/// instance interfaces, sends mapping-only IPC to the firewall executor, holds
/// no Linux capabilities, and never reaches nft, Docker, or Incus directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpnpRequirements {
    /// The user the service runs as.
    pub user: User,
    /// How the service reaches the firewall.
    pub access: Access,
    /// Which interfaces the service may bind.
    pub network: NetworkBinding,
    /// Which host daemons the service may reach.
    pub daemon_access: DaemonAccess,
    /// The complete capability set granted to the service.
    pub capabilities: &'static [Capability],
}

/// The requirements the `UPnP` service declares to its deployment.
pub const REQUIREMENTS: UpnpRequirements = UpnpRequirements {
    user: User::SeparateUnprivileged,
    access: Access::MappingOnlyIpc,
    network: NetworkBinding::HostInstanceInterfacesOnly,
    daemon_access: DaemonAccess::None,
    capabilities: &[],
};

/// The lifecycle state of the `UPnP` service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceStatus {
    /// The service is not listening.
    Stopped,
    /// The service is listening on the reported addresses.
    Running {
        /// The bound SSDP socket.
        ssdp_addr: SocketAddr,
        /// The bound HTTP control listener.
        http_addr: SocketAddr,
    },
    /// The service could not start; the reason names the address and cause.
    Failed {
        /// Why the service failed to start.
        reason: String,
    },
}

struct State {
    status: ServiceStatus,
    running: Option<RunningServer>,
}

/// The `UPnP` responder over a mapping-only backend.
pub struct UpnpService {
    config: UpnpServiceConfig,
    backend: Arc<dyn MappingBackend>,
    state: Mutex<State>,
}

impl UpnpService {
    /// Build the service over a mapping-only backend.
    #[must_use]
    pub fn new(config: UpnpServiceConfig, backend: Arc<dyn MappingBackend>) -> Self {
        Self {
            config,
            backend,
            state: Mutex::new(State {
                status: ServiceStatus::Stopped,
                running: None,
            }),
        }
    }

    /// Build the service with the firewall executor backend from `config`.
    #[must_use]
    pub fn with_firewall_executor(config: UpnpServiceConfig) -> Self {
        let backend = Arc::new(FirewallExecutorBackend::new(
            config.executor_socket().to_path_buf(),
            config.executor_token(),
        ));
        Self::new(config, backend)
    }

    /// The deployment requirements the service declares.
    #[must_use]
    pub const fn capabilities(&self) -> UpnpRequirements {
        REQUIREMENTS
    }

    /// The current lifecycle state.
    #[must_use]
    pub fn status(&self) -> ServiceStatus {
        self.lock().status.clone()
    }

    /// Bind the SSDP and HTTP listeners and start answering.
    ///
    /// A failed bind stops any previous responder and reports
    /// [`ServiceStatus::Failed`] with the listener address and reason; the
    /// service never panics on a bind failure.
    pub async fn start(&self) -> ServiceStatus {
        let previous = self.take_running();
        if let Some(server) = previous {
            server.stop().await;
        }

        let gateway = Arc::new(UpnpGateway::new(
            Arc::new(BackendFirewall::new(Arc::clone(&self.backend))),
            self.config.max_ttl_seconds(),
        ));
        match upnp_igd::start(
            gateway,
            self.config.ssdp_bind(),
            self.config.http_bind(),
            self.config.location_host(),
        )
        .await
        {
            Ok(server) => {
                let status = ServiceStatus::Running {
                    ssdp_addr: server.ssdp_addr(),
                    http_addr: server.http_addr(),
                };
                let mut state = self.lock();
                state.status = status.clone();
                state.running = Some(server);
                status
            }
            Err(failure) => {
                let status = ServiceStatus::Failed {
                    reason: failure.to_string(),
                };
                self.lock().status = status.clone();
                status
            }
        }
    }

    /// Stop the responder and release both sockets.
    pub async fn stop(&self) {
        let running = self.take_running();
        self.lock().status = ServiceStatus::Stopped;
        if let Some(server) = running {
            server.stop().await;
        }
    }

    /// Add or replace a dynamic mapping through the backend.
    ///
    /// # Errors
    ///
    /// Returns the backend's structured failure, including
    /// [`DomainError::Unavailable`] when the firewall executor cannot be
    /// reached.
    pub async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.backend.add_mapping(provider_id, request).await
    }

    /// Remove a dynamic mapping through the backend.
    ///
    /// # Errors
    ///
    /// Returns the backend's structured failure, including
    /// [`DomainError::Unavailable`] when the firewall executor cannot be
    /// reached.
    pub async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        self.backend
            .remove_mapping(provider_id, protocol, public_port)
            .await
    }

    fn take_running(&self) -> Option<RunningServer> {
        self.lock().running.take()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
