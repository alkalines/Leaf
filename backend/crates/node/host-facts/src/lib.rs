//! Host facts service: read-only host metrics and addresses behind private
//! Unix IPC, separate from the network-facing agent.

pub mod error;
pub mod facts;
pub mod ipc;
pub mod service;

pub use error::HostFactsError;
pub use facts::{HostFacts, HostFactsSource, LoadAverage, SystemHostFacts};
pub use ipc::{
    HostFactsClient, HostFactsOp, HostFactsRequest, HostFactsResponse, HostFactsToken,
    MAX_FRAME_BYTES, TOKEN_ENV, serve,
};
pub use service::{
    Access, Capability, HostFactsRequirements, HostFactsService, IpcTransport, Listener,
    NetworkMode, REQUIREMENTS, User,
};
