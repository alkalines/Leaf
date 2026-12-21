//! Panel tunnel sessions: authorize each stream and action, check origins,
//! rate limit, mint scoped capabilities, bridge frames, and revoke active
//! streams when permissions or credentials change.

pub mod config;
pub mod kind;
pub mod manager;
pub mod permission;
mod rate_limit;
pub mod session;
pub mod transport;

pub use config::{
    DEFAULT_MAX_BUFFERED_FRAMES, DEFAULT_MAX_FRAME_BYTES, DEFAULT_MAX_STREAM_BYTES,
    DEFAULT_SLOW_CONSUMER_TIMEOUT_SECONDS, OpenRateLimit, Origin, TunnelConfig,
};
pub use kind::{TunnelAction, TunnelKind};
pub use manager::{
    SessionRevocationNotifier, TunnelCapability, TunnelCapabilityRequest, TunnelOpenRequest,
    TunnelSessionManager,
};
pub use permission::{TunnelActor, authorize};
pub use session::{
    TunnelAuditRecord, TunnelCloseReason, TunnelSession, TunnelSessionHandle, TunnelSessionId,
    TunnelSessionState,
};
pub use transport::{TunnelFrame, TunnelStream, TunnelTransport, TunnelTransportRequest};
