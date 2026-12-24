//! Versioned encrypted envelopes and streaming frames.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use serde::{Deserialize, Serialize};

use crate::{
    E2eeError, ENVELOPE_VERSION, SUITE_V1, decode_b64, decode_fixed, encode_b64, push_field,
    push_u64, random_bytes,
};

/// How far a message timestamp may be from the receiver's clock.
pub const MAX_SKEW_MS: i64 = 5 * 60 * 1_000;

/// The sliding replay window, in sequence numbers.
pub const REPLAY_WINDOW: u64 = 128;

/// The largest plaintext one envelope may carry.
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024 * 1024;

/// The chunk size used by [`seal_stream`].
pub const STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// Which side of a session sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The handshake initiator sends to the responder.
    InitiatorToResponder,
    /// The responder sends to the initiator.
    ResponderToInitiator,
}

impl Direction {
    /// The opposite direction.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::InitiatorToResponder => Self::ResponderToInitiator,
            Self::ResponderToInitiator => Self::InitiatorToResponder,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::InitiatorToResponder => "initiator_to_responder",
            Self::ResponderToInitiator => "responder_to_initiator",
        }
    }
}

/// One encrypted message between the panel and a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// Format version.
    pub v: u8,
    /// Suite identifier.
    pub suite: String,
    /// Session identifier, base64.
    pub session_id: String,
    /// Direction of travel.
    pub direction: Direction,
    /// Per-direction sequence number, starting at 1.
    pub seq: u64,
    /// Request identifier, base64 16 bytes.
    pub request_id: String,
    /// Sender timestamp in Unix milliseconds.
    pub timestamp_ms: i64,
    /// AEAD nonce, base64 12 bytes.
    pub nonce: String,
    /// AEAD ciphertext, base64.
    pub ciphertext: String,
}

/// The plaintext opened from an envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedEnvelope {
    /// The request identifier the envelope carried.
    pub request_id: [u8; 16],
    /// The sequence number.
    pub seq: u64,
    /// The decrypted plaintext.
    pub plaintext: Vec<u8>,
}

impl Envelope {
    /// Parse an envelope from JSON bytes.
    ///
    /// # Errors
    ///
    /// Returns a malformed error when the JSON does not decode.
    pub fn from_json(bytes: &[u8]) -> Result<Self, E2eeError> {
        serde_json::from_slice(bytes)
            .map_err(|error| E2eeError::malformed("envelope", error.to_string()))
    }

    /// Serialize the envelope as JSON bytes.
    ///
    /// # Errors
    ///
    /// Returns a malformed error when serialization fails.
    pub fn to_json(&self) -> Result<Vec<u8>, E2eeError> {
        serde_json::to_vec(self)
            .map_err(|error| E2eeError::malformed("envelope", error.to_string()))
    }

    /// Validate the fixed fields and decode the session id and request id.
    ///
    /// # Errors
    ///
    /// Returns a version, suite, or malformed error.
    pub fn validate(&self) -> Result<EnvelopeFields, E2eeError> {
        if self.v != ENVELOPE_VERSION {
            return Err(E2eeError::UnsupportedVersion(self.v));
        }
        if self.suite != SUITE_V1 {
            return Err(E2eeError::UnsupportedSuite(self.suite.clone()));
        }
        let session_id = decode_fixed::<16>("envelope.session_id", &self.session_id)?;
        let request_id = decode_fixed::<16>("envelope.request_id", &self.request_id)?;
        let nonce = decode_fixed::<12>("envelope.nonce", &self.nonce)?;
        let ciphertext = decode_b64("envelope.ciphertext", &self.ciphertext)?;
        if ciphertext.len() > MAX_MESSAGE_BYTES + 16 {
            return Err(E2eeError::malformed(
                "envelope.ciphertext",
                "message is too large",
            ));
        }
        Ok(EnvelopeFields {
            session_id,
            request_id,
            nonce,
            ciphertext,
        })
    }

    /// The associated data bound by the AEAD tag.
    #[must_use]
    pub fn aad_bytes(&self) -> Vec<u8> {
        let mut aad = Vec::new();
        push_field(&mut aad, b"leaf/e2ee/v1/envelope");
        push_field(&mut aad, &[self.v]);
        push_field(&mut aad, self.suite.as_bytes());
        push_field(&mut aad, self.session_id.as_bytes());
        push_field(&mut aad, self.direction.as_str().as_bytes());
        push_u64(&mut aad, self.seq);
        push_field(&mut aad, self.request_id.as_bytes());
        push_field(&mut aad, &self.timestamp_ms.to_be_bytes());
        push_field(&mut aad, self.nonce.as_bytes());
        aad
    }
}

/// The decoded binary fields of an envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeFields {
    /// Session id.
    pub session_id: [u8; 16],
    /// Request id.
    pub request_id: [u8; 16],
    /// Nonce.
    pub nonce: [u8; 12],
    /// Ciphertext.
    pub ciphertext: Vec<u8>,
}

/// Encrypt one payload and build an envelope.
///
/// # Errors
///
/// Returns a malformed error when the plaintext is too large or encryption
/// fails.
#[allow(clippy::too_many_arguments)]
pub(crate) fn seal_envelope(
    key: &[u8; 32],
    session_id: [u8; 16],
    direction: Direction,
    seq: u64,
    request_id: [u8; 16],
    timestamp_ms: i64,
    plaintext: &[u8],
) -> Result<Envelope, E2eeError> {
    if plaintext.len() > MAX_MESSAGE_BYTES {
        return Err(E2eeError::malformed(
            "envelope.plaintext",
            "message is too large",
        ));
    }
    let nonce_bytes = random_bytes::<12>();
    let mut envelope = Envelope {
        v: ENVELOPE_VERSION,
        suite: SUITE_V1.to_owned(),
        session_id: encode_b64(&session_id),
        direction,
        seq,
        request_id: encode_b64(&request_id),
        timestamp_ms,
        nonce: encode_b64(&nonce_bytes),
        ciphertext: String::new(),
    };
    let aad = envelope.aad_bytes();
    let cipher = ChaCha20Poly1305::new(&chacha20poly1305::Key::from(*key));
    let ciphertext = cipher
        .encrypt(
            &Nonce::from(nonce_bytes),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| E2eeError::DecryptionFailed)?;
    envelope.ciphertext = encode_b64(&ciphertext);
    Ok(envelope)
}

/// Decrypt an envelope after its fields were validated.
///
/// # Errors
///
/// Returns [`E2eeError::DecryptionFailed`] when authentication fails.
pub(crate) fn open_envelope(
    key: &[u8; 32],
    envelope: &Envelope,
    fields: &EnvelopeFields,
) -> Result<Vec<u8>, E2eeError> {
    let aad = envelope.aad_bytes();
    let cipher = ChaCha20Poly1305::new(&chacha20poly1305::Key::from(*key));
    cipher
        .decrypt(
            &Nonce::from(fields.nonce),
            Payload {
                msg: &fields.ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| E2eeError::DecryptionFailed)
}

/// A sliding replay window over sequence numbers.
#[derive(Debug, Clone, Default)]
pub struct ReplayWindow {
    highest: u64,
    bitmap: u128,
}

impl ReplayWindow {
    /// Build an empty window.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record `seq` if it is fresh and inside the window.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::Replay`] for a duplicate or out-of-window sequence.
    pub fn accept(&mut self, seq: u64) -> Result<(), E2eeError> {
        if seq == 0 {
            return Err(E2eeError::Replay);
        }
        if seq > self.highest {
            let shift = seq - self.highest;
            if shift >= REPLAY_WINDOW {
                self.bitmap = 0;
            } else {
                self.bitmap <<= shift;
            }
            self.bitmap |= 1;
            self.highest = seq;
            return Ok(());
        }
        let distance = self.highest - seq;
        if distance >= REPLAY_WINDOW {
            return Err(E2eeError::Replay);
        }
        let mask = 1u128 << distance;
        if self.bitmap & mask != 0 {
            return Err(E2eeError::Replay);
        }
        self.bitmap |= mask;
        Ok(())
    }

    /// The highest accepted sequence number.
    #[must_use]
    pub fn highest(&self) -> u64 {
        self.highest
    }
}

/// Seal `plaintext` as a sequence of independently authenticated envelope
/// frames, each with a fresh request id.
///
/// # Errors
///
/// Propagates a sealing error from the session.
pub fn seal_stream(
    session: &crate::Session,
    plaintext: &[u8],
    now_ms: i64,
) -> Result<Vec<Envelope>, E2eeError> {
    let chunks: Vec<&[u8]> = if plaintext.is_empty() {
        vec![&[]]
    } else {
        plaintext.chunks(STREAM_CHUNK_BYTES).collect()
    };
    chunks
        .into_iter()
        .map(|chunk| session.seal(&random_bytes::<16>(), chunk, now_ms))
        .collect()
}

/// Open a sequence of envelope frames and concatenate their plaintexts.
///
/// # Errors
///
/// Propagates an open error from the session, including replay or tampering.
pub fn open_stream(
    session: &crate::Session,
    frames: &[Envelope],
    now_ms: i64,
) -> Result<Vec<u8>, E2eeError> {
    let mut plaintext = Vec::new();
    for frame in frames {
        let opened = session.open(frame, now_ms)?;
        plaintext.extend_from_slice(&opened.plaintext);
    }
    Ok(plaintext)
}
