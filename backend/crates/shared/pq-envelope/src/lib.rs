//! Post-quantum body envelope for panel↔node traffic: two-pass ML-KEM-768
//! handshake, HKDF-SHA-256 key schedule, and AES-256-GCM records.
//!
//! The panel initiates the handshake with an ephemeral ML-KEM-768 key and a
//! ciphertext to the node's static ML-KEM-768 key; the node replies with a
//! ciphertext to the panel's ephemeral key. Both sides bind the TLS exporter
//! into the root secret, derive per-direction keys, and seal every message body
//! as a versioned record with a strict sequence number.

mod error;
mod handshake;
mod keys;
mod session;

pub use error::EnvelopeError;
pub use handshake::{
    HandshakeInit, HandshakeReply, InitiatorPending, accept_handshake, begin_handshake,
};
pub use keys::{NodePublicKey, NodeStaticKey, PUBLIC_KEY_LEN, SECRET_KEY_LEN};
pub use session::{
    ContentType, ENVELOPE_VERSION, EnvelopeLimits, EnvelopeSession, OpenedRecord, OperationId,
    SESSION_ID_LEN,
};

#[cfg(test)]
mod tests;
