//! `UPnP` service: a separate unprivileged responder that maps dynamic ports
//! through the firewall executor over private IPC.

pub mod backend;
pub mod config;
pub mod error;
pub mod executor;
pub mod service;

pub use backend::MappingBackend;
pub use config::{MAX_TTL_SECONDS, NODE_PORT, PANEL_PORTS, UpnpServiceConfig};
pub use error::UpnpServiceError;
pub use executor::FirewallExecutorBackend;
pub use service::{
    Access, Capability, DaemonAccess, NetworkBinding, REQUIREMENTS, ServiceStatus,
    UpnpRequirements, UpnpService, User,
};
