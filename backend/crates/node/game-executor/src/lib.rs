//! Game executor: runs Wings in its own process with a node-local credential
//! and restricted workload roots, separate from the network-facing agent.
//!
//! The executor owns the Wings process lifecycle, delivers a rotatable
//! node-local shim credential through a `0600` file and restricted
//! environment, and reaches Docker only through the Docker policy broker's
//! Unix socket.

pub mod config;
pub mod error;
pub mod runner;
pub mod service;

pub use config::{
    DOCKER_SOCKET_PATHS, GameExecutorConfig, GameExecutorSettings, NodeLocalCredential,
    PANEL_CREDENTIAL_PREFIXES, ShimEndpoint,
};
pub use error::GameExecutorError;
pub use runner::{ProcessCommand, ProcessHandle, ProcessRunner, TokioProcessRunner};
pub use service::{
    CREDENTIAL_ENV, CREDENTIAL_FILE_ENV, Capability, DOCKER_HOST_ENV, DockerAccess,
    ExecutorRequirements, GAME_NETWORK_ENV, GameExecutor, GameExecutorStatus, NetworkMode,
    NewCredential, REQUIREMENTS, SHIM_ENDPOINT_ENV,
};
