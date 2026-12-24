//! Hybrid post-quantum identity keys, authenticated handshakes, and encrypted
//! envelopes for panel-node traffic.
//!
//! The crate is shared by the panel and the node agent. It owns no transport,
//! no HTTP types, and no panel-only dependencies: both sides use the same key
//! types, canonical transcripts, envelope codec, and session replay state.

pub mod cache;
pub mod envelope;
pub mod handshake;
pub mod keys;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

pub use cache::SessionCache;
pub use envelope::{
    Direction, Envelope, MAX_MESSAGE_BYTES, MAX_SKEW_MS, REPLAY_WINDOW, STREAM_CHUNK_BYTES,
    open_stream, seal_stream,
};
pub use handshake::{Hello, PendingHandshake, Reply, Role, Session, initiate, respond};
pub use keys::{
    HybridKemCiphertext, HybridKemKeypair, HybridKemPublicKey, HybridSignature, HybridSigningKey,
    HybridVerifyingKey, IdentityKeypair, IdentityPublic, NodeBinding, SealedBootstrap,
    derive_node_ticket_key, open_bootstrap, seal_bootstrap, sign_node_binding, verify_node_binding,
};

/// The only supported hybrid suite in v1.
pub const SUITE_V1: &str = "hybrid-x25519-mlkem768-ed25519-mldsa65-chacha20poly1305";

/// The envelope and handshake format version.
pub const ENVELOPE_VERSION: u8 = 1;

/// Default session lifetime (fifteen minutes).
pub const SESSION_TTL_MS: i64 = 15 * 60 * 1_000;

/// Default maximum messages one session may carry in one direction.
pub const SESSION_MAX_MESSAGES: u64 = 100_000;

/// Default maximum plaintext bytes one session may carry in one direction.
pub const SESSION_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// Default maximum cached sessions.
pub const DEFAULT_MAX_SESSIONS: usize = 1_024;

/// Why a key, handshake, envelope, or session operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum E2eeError {
    /// A key, signature, nonce, or ciphertext had the wrong shape.
    #[error("malformed {field}: {reason}")]
    Malformed {
        /// The offending field.
        field: &'static str,
        /// Why it was rejected.
        reason: String,
    },
    /// A stored secret key file could not be decoded.
    #[error("invalid secret key material: {0}")]
    InvalidSecret(String),
    /// A hybrid signature did not verify.
    #[error("the hybrid signature does not verify")]
    InvalidSignature,
    /// The envelope or handshake version is not supported.
    #[error("unsupported envelope version {0}")]
    UnsupportedVersion(u8),
    /// The suite is unknown or classical-only.
    #[error("unsupported or downgraded suite `{0}`")]
    UnsupportedSuite(String),
    /// The envelope names another session.
    #[error("the envelope names another session")]
    WrongSession,
    /// The envelope travels in the wrong direction for this session.
    #[error("the envelope travels in the wrong direction")]
    WrongDirection,
    /// The session is bound to another node.
    #[error("the session is bound to another node")]
    WrongNode,
    /// The timestamp is outside the allowed clock skew.
    #[error("the timestamp is outside the allowed clock skew")]
    StaleTimestamp,
    /// The sequence number was already seen or fell out of the replay window.
    #[error("the envelope is a replay or outside the replay window")]
    Replay,
    /// The request id was already accepted in this session.
    #[error("the request id was already used in this session")]
    ReusedRequestId,
    /// A response carried another request id than the request it answers.
    #[error("the response carries another request id")]
    RequestMismatch,
    /// The ciphertext failed authentication.
    #[error("the ciphertext failed authentication")]
    DecryptionFailed,
    /// The session has expired or exceeded its message or byte limit.
    #[error("the session is expired or exceeded its limits")]
    Expired,
    /// The session was not found in the cache.
    #[error("the session is not active")]
    SessionNotFound,
    /// The pinned panel identity does not match the response.
    #[error("the pinned panel identity does not match")]
    PanelMismatch,
    /// A node identity binding is invalid or does not match the node.
    #[error("the node identity binding is invalid: {0}")]
    InvalidBinding(String),
}

impl E2eeError {
    pub(crate) fn malformed(field: &'static str, reason: impl Into<String>) -> Self {
        Self::Malformed {
            field,
            reason: reason.into(),
        }
    }
}

pub(crate) fn encode_b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub(crate) fn decode_b64(field: &'static str, text: &str) -> Result<Vec<u8>, E2eeError> {
    STANDARD
        .decode(text)
        .map_err(|error| E2eeError::malformed(field, error.to_string()))
}

pub(crate) fn decode_fixed<const N: usize>(
    field: &'static str,
    text: &str,
) -> Result<[u8; N], E2eeError> {
    let bytes = decode_b64(field, text)?;
    bytes
        .try_into()
        .map_err(|_| E2eeError::malformed(field, format!("expected {N} bytes")))
}

pub(crate) fn push_field(buffer: &mut Vec<u8>, bytes: &[u8]) {
    buffer.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    buffer.extend_from_slice(bytes);
}

pub(crate) fn push_u64(buffer: &mut Vec<u8>, value: u64) {
    buffer.extend_from_slice(&value.to_be_bytes());
}

/// A fresh 16-byte request identifier for an E2EE request.
#[must_use]
pub fn new_request_id() -> [u8; 16] {
    random_bytes::<16>()
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    let mut rng = rand::rng();
    rand::RngExt::fill(&mut rng, &mut bytes);
    bytes
}
