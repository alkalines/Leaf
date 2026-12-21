//! Docker policy broker: validates workload Docker requests against an
//! allowlist (roots, images, mounts, devices, networks, capabilities) and
//! refuses privileged or host-namespace requests.
//!
//! The broker is the only process that holds the Docker Unix socket. It
//! exposes a private, token-authenticated Unix socket to the game executor and
//! forwards only validated container, exec, image, and network requests.

pub mod error;
pub mod ipc;
pub mod policy;
pub mod protocol;
pub mod service;
pub mod transport;
mod workload;

pub use error::BrokerError;
pub use ipc::{BrokerToken, DockerPolicyBrokerClient, MAX_FRAME_BYTES, TOKEN_ENV, serve};
pub use policy::BrokerPolicy;
pub use protocol::{DockerRequest, DockerResponse};
pub use service::{
    Access, BrokerRequirements, Capability, DockerPolicyBroker, DockerTransport, IpcTransport,
    NetworkMode, REQUIREMENTS, User,
};
pub use transport::UnixDockerTransport;
