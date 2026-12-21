//! Errors raised by the node protocol framing.

use pq_envelope::EnvelopeError;
use thiserror::Error;

/// Why a control message or binary frame was refused.
#[derive(Debug, Error)]
pub enum ProtocolError {
    /// The envelope refused the record (authentication, sequence, closed).
    #[error("envelope: {0}")]
    Envelope(#[from] EnvelopeError),

    /// The control message names a protocol version this build does not speak.
    #[error("unsupported protocol version {found}; this build speaks {supported}")]
    UnsupportedVersion {
        /// The version found in the message.
        found: u16,
        /// The version this build supports.
        supported: u16,
    },

    /// The message or frame is not well formed.
    #[error("malformed node protocol message: {0}")]
    Malformed(String),

    /// The message or frame exceeds its size bound.
    #[error("node protocol message of {len} bytes exceeds the {max}-byte limit")]
    Oversized {
        /// The actual length.
        len: usize,
        /// The allowed maximum.
        max: usize,
    },
}
