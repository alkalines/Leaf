//! Versioned typed JSON control messages and bounded binary frames carried
//! inside the post-quantum node envelope.

pub mod config;
pub mod control;
pub mod error;
pub mod event;
pub mod frame;
pub mod observed_state;
pub mod session;
pub mod session_auth;
pub mod transfer;
pub mod tunnel;

pub use control::{ControlKind, ControlMessage, MAX_CONTROL_BYTES, PROTOCOL_VERSION};
pub use error::ProtocolError;
pub use frame::{BinaryFrame, MAX_FRAME_CHUNK_BYTES};
pub use session::{ProtocolMessage, ProtocolSession};

#[cfg(test)]
mod tests;
