//! Firewall executor: a narrow local service that owns host firewall
//! authority (`CAP_NET_ADMIN` only, host network namespace) behind a Unix
//! socket and accepts validated desired-state operations, never raw nft
//! scripts.
//!
//! The deployment gives this service the host network namespace and
//! `CAP_NET_ADMIN` only. It opens a private Unix socket for the agent, never a
//! TCP listener, and never receives the Docker or Incus daemon sockets. The
//! state file path is configured on the wrapped `NftFirewallManager` through
//! `with_state_path`, defaulting to a file under the deployment's state
//! directory.

pub mod ipc;
pub mod protocol;
pub mod service;

pub use ipc::{ExecutorClient, ExecutorToken, MAX_FRAME_BYTES, TOKEN_ENV, serve};
pub use protocol::{
    AddMappingRequest, ApplyInstanceRequest, DesiredInstance, DesiredMapping, DesiredRule,
    ExecutorRequest, ExecutorResponse, FindInstanceRequest, FirewallDesiredState,
    InstanceTargetSpec, RawScriptRequest, RemoveMappingRequest,
};
pub use service::{
    Capability, EnforcementStatus, ExecutorError, ExecutorRequirements, ExecutorStatus,
    FirewallExecutor, NetworkMode, REQUIREMENTS,
};
