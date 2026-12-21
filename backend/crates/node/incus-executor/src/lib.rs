//! Incus executor: a narrow local service holding only the Incus unix socket,
//! exposing typed pool and instance operations over private Unix IPC.

pub mod ipc;
pub mod protocol;
pub mod service;

pub use ipc::{ExecutorToken, IncusExecutorClient, MAX_FRAME_BYTES, TOKEN_ENV, serve};
pub use protocol::{
    ALLOWED_POOL_DRIVERS, DeletePoolRequest, ExecutorRequest, ExecutorResponse,
    InstanceCreateRequest, InstanceKind, InstanceLifecycle, InstanceNameRequest, InstanceStatus,
    InstanceSummary, MAX_NAME_BYTES, PoolRequest, PoolSummary,
};
pub use service::{
    Access, Capability, DEFAULT_STATE_DIR, ExecutorError, ExecutorRequirements, ExecutorSettings,
    INCUS_STATE_DIR, IncusExecutor, NetworkMode, REQUIREMENTS,
};
