//! Envelope failure kinds.

use thiserror::Error;

/// A failure while establishing or using a post-quantum envelope session.
///
/// Every variant is safe to record in a tracing field: none carries key or
/// plaintext material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum EnvelopeError {
    /// The input bytes do not form a valid envelope record or handshake message.
    #[error("malformed envelope input")]
    Malformed,
    /// The record or handshake uses an envelope version this implementation does not accept.
    #[error("unsupported envelope version")]
    UnsupportedVersion,
    /// A key or key encoding is invalid.
    #[error("invalid envelope key")]
    InvalidKey,
    /// The record tag or handshake binding did not verify.
    #[error("envelope authentication failed")]
    Authentication,
    /// A record arrived with an unexpected epoch or sequence number.
    #[error("envelope sequence violation")]
    Sequence,
    /// A record would exceed the configured per-direction record or byte limit.
    #[error("envelope limit exceeded")]
    Limit,
    /// The TLS exporter is missing or changed between handshake steps.
    #[error("invalid TLS exporter binding")]
    Exporter,
    /// The session was zeroized or closed by an earlier failure.
    #[error("envelope session is closed")]
    Closed,
    /// The HKDF key schedule could not expand the requested output.
    #[error("envelope key schedule failed")]
    KeySchedule,
}
