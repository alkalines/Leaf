//! Unified tunnel streams: scoped capabilities, bounded flow control, limits,
//! timeouts, cancellation, revocation, and audit records.
//!
//! The manager is transport-free; `agent-grpc` maps tunnel control messages and
//! binary frames onto it. Local providers attach through the
//! [`TunnelAttachment`] port and kinds without a provider report
//! `AttachmentUnavailable`.

mod attachment;
mod backup;
mod file;
mod limits;
mod manager;
mod request;
mod timers;

pub use attachment::{TunnelAttachment, TunnelAttachments, TunnelStream, UnavailableAttachment};
pub use backup::BackupTunnelAttachment;
pub use file::FileTunnelAttachment;
pub use limits::{
    DEFAULT_ABSOLUTE_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_FRAME_BYTES,
    DEFAULT_MAX_IN_FLIGHT_FRAMES, DEFAULT_MAX_OPEN_RATE_PER_MINUTE, DEFAULT_MAX_OPEN_STREAMS,
    DEFAULT_MAX_STREAM_BYTES, TunnelLimits,
};
pub use manager::{
    TunnelAuditEvent, TunnelCloseReason, TunnelError, TunnelHandle, TunnelManager, TunnelOutput,
};
pub use node_protocol::tunnel::TunnelKind;
pub use request::TunnelRequest;
pub use timers::{ManualTimers, SystemTimers, TunnelTimers};

#[cfg(test)]
mod tests;
