//! The two-message authenticated hybrid handshake and the resulting session.

use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use hkdf::Hkdf;
use ml_kem::ml_kem_768::{Ciphertext as MlKemCiphertext, DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate as _, Encapsulate as _, KeyExport as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519Secret};
use zeroize::Zeroizing;

use crate::envelope::{
    Direction, Envelope, EnvelopeFields, MAX_SKEW_MS, OpenedEnvelope, ReplayWindow, open_envelope,
    seal_envelope,
};
use crate::keys::{HybridSignature, IdentityKeypair, IdentityPublic};
use crate::{
    E2eeError, ENVELOPE_VERSION, REPLAY_WINDOW, SESSION_MAX_BYTES, SESSION_MAX_MESSAGES,
    SESSION_TTL_MS, SUITE_V1, decode_b64, decode_fixed, encode_b64, push_field, random_bytes,
};

/// The role a principal plays in one handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The side that sends the first message.
    Initiator,
    /// The side that answers the first message.
    Responder,
}

impl Role {
    const fn send_direction(self) -> Direction {
        match self {
            Self::Initiator => Direction::InitiatorToResponder,
            Self::Responder => Direction::ResponderToInitiator,
        }
    }

    const fn recv_direction(self) -> Direction {
        self.send_direction().opposite()
    }
}

/// The first handshake message, sent by the initiator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    /// Format version.
    pub v: u8,
    /// Suite identifier.
    pub suite: String,
    /// Session identifier, base64 16 bytes.
    pub session_id: String,
    /// The node the session is bound to.
    pub node_id: String,
    /// The initiator identity fingerprint.
    pub initiator_fingerprint: String,
    /// Ephemeral X25519 public key, base64 32 bytes.
    pub ephemeral_x25519: String,
    /// Ephemeral ML-KEM-768 encapsulation key, base64.
    pub ephemeral_ml_kem: String,
    /// ML-KEM-768 ciphertext to the responder's long-term KEM key, base64.
    pub kem_ciphertext: String,
    /// Random nonce, base64 32 bytes.
    pub nonce: String,
    /// Sender timestamp in Unix milliseconds.
    pub timestamp_ms: i64,
    /// Hybrid signature over the canonical transcript.
    pub signature: HybridSignature,
}

/// The second handshake message, sent by the responder.
#[derive(Clone, Serialize, Deserialize)]
pub struct Reply {
    /// Format version.
    pub v: u8,
    /// Suite identifier.
    pub suite: String,
    /// Session identifier, base64 16 bytes.
    pub session_id: String,
    /// The node the session is bound to.
    pub node_id: String,
    /// The responder identity fingerprint.
    pub responder_fingerprint: String,
    /// Ephemeral X25519 public key, base64 32 bytes.
    pub ephemeral_x25519: String,
    /// ML-KEM-768 ciphertext to the initiator's ephemeral KEM key, base64.
    pub ml_kem_ciphertext: String,
    /// Random nonce, base64 32 bytes.
    pub nonce: String,
    /// Sender timestamp in Unix milliseconds.
    pub timestamp_ms: i64,
    /// Hybrid signature over the canonical transcript.
    pub signature: HybridSignature,
}

impl fmt::Debug for Reply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Reply")
            .field("session_id", &self.session_id)
            .field("node_id", &self.node_id)
            .finish_non_exhaustive()
    }
}

#[allow(clippy::too_many_arguments)]
fn hello_signing_fields(
    v: u8,
    suite: &str,
    session_id: &str,
    node_id: &str,
    initiator_fingerprint: &str,
    ephemeral_x25519: &str,
    ephemeral_ml_kem: &str,
    kem_ciphertext: &str,
    nonce: &str,
    timestamp_ms: i64,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_field(&mut bytes, b"leaf/e2ee/v1/hello");
    push_field(&mut bytes, &[v]);
    push_field(&mut bytes, suite.as_bytes());
    push_field(&mut bytes, session_id.as_bytes());
    push_field(&mut bytes, node_id.as_bytes());
    push_field(&mut bytes, initiator_fingerprint.as_bytes());
    push_field(&mut bytes, ephemeral_x25519.as_bytes());
    push_field(&mut bytes, ephemeral_ml_kem.as_bytes());
    push_field(&mut bytes, kem_ciphertext.as_bytes());
    push_field(&mut bytes, nonce.as_bytes());
    push_field(&mut bytes, &timestamp_ms.to_be_bytes());
    bytes
}

fn hello_signing_bytes(hello: &Hello) -> Vec<u8> {
    hello_signing_fields(
        hello.v,
        &hello.suite,
        &hello.session_id,
        &hello.node_id,
        &hello.initiator_fingerprint,
        &hello.ephemeral_x25519,
        &hello.ephemeral_ml_kem,
        &hello.kem_ciphertext,
        &hello.nonce,
        hello.timestamp_ms,
    )
}

fn hello_transcript_bytes(hello: &Hello) -> Vec<u8> {
    let mut bytes = hello_signing_bytes(hello);
    hello.signature.canonical_bytes(&mut bytes);
    bytes
}

#[allow(clippy::too_many_arguments)]
fn reply_signing_fields(
    hello_hash: &[u8; 32],
    v: u8,
    suite: &str,
    session_id: &str,
    node_id: &str,
    responder_fingerprint: &str,
    ephemeral_x25519: &str,
    ml_kem_ciphertext: &str,
    nonce: &str,
    timestamp_ms: i64,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_field(&mut bytes, b"leaf/e2ee/v1/reply");
    push_field(&mut bytes, hello_hash);
    push_field(&mut bytes, &[v]);
    push_field(&mut bytes, suite.as_bytes());
    push_field(&mut bytes, session_id.as_bytes());
    push_field(&mut bytes, node_id.as_bytes());
    push_field(&mut bytes, responder_fingerprint.as_bytes());
    push_field(&mut bytes, ephemeral_x25519.as_bytes());
    push_field(&mut bytes, ml_kem_ciphertext.as_bytes());
    push_field(&mut bytes, nonce.as_bytes());
    push_field(&mut bytes, &timestamp_ms.to_be_bytes());
    bytes
}

fn reply_signing_bytes(hello_hash: &[u8; 32], reply: &Reply) -> Vec<u8> {
    reply_signing_fields(
        hello_hash,
        reply.v,
        &reply.suite,
        &reply.session_id,
        &reply.node_id,
        &reply.responder_fingerprint,
        &reply.ephemeral_x25519,
        &reply.ml_kem_ciphertext,
        &reply.nonce,
        reply.timestamp_ms,
    )
}

fn reply_transcript_bytes(hello_hash: &[u8; 32], reply: &Reply) -> Vec<u8> {
    let mut bytes = reply_signing_bytes(hello_hash, reply);
    reply.signature.canonical_bytes(&mut bytes);
    bytes
}

fn check_timestamp(timestamp_ms: i64, now_ms: i64) -> Result<(), E2eeError> {
    let skew = now_ms.saturating_sub(timestamp_ms).unsigned_abs();
    if skew > MAX_SKEW_MS.cast_unsigned() {
        return Err(E2eeError::StaleTimestamp);
    }
    Ok(())
}

fn derive_session_keys(
    transcript_hash: &[u8; 32],
    ikm: &[u8],
    role: Role,
) -> Result<([u8; 32], [u8; 32]), E2eeError> {
    let hkdf = Hkdf::<Sha256>::new(Some(transcript_hash), ikm);
    let mut initiator_to_responder = [0u8; 32];
    let mut responder_to_initiator = [0u8; 32];
    hkdf.expand(
        b"leaf/e2ee/v1/key/initiator_to_responder",
        &mut initiator_to_responder,
    )
    .map_err(|_| E2eeError::malformed("session", "key derivation failed"))?;
    hkdf.expand(
        b"leaf/e2ee/v1/key/responder_to_initiator",
        &mut responder_to_initiator,
    )
    .map_err(|_| E2eeError::malformed("session", "key derivation failed"))?;
    Ok(match role {
        Role::Initiator => (initiator_to_responder, responder_to_initiator),
        Role::Responder => (responder_to_initiator, initiator_to_responder),
    })
}

/// The state an initiator keeps between sending `Hello` and receiving `Reply`.
pub struct PendingHandshake {
    session_id: [u8; 16],
    node_id: String,
    local_fingerprint: String,
    peer_fingerprint: String,
    ephemeral_x25519: Zeroizing<[u8; 32]>,
    ephemeral_ml_kem: DecapsulationKey,
    long_shared: Zeroizing<Vec<u8>>,
    hello_hash: [u8; 32],
    hello_transcript: Vec<u8>,
}

impl fmt::Debug for PendingHandshake {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingHandshake")
            .field("session_id", &encode_b64(&self.session_id))
            .field("node_id", &self.node_id)
            .finish_non_exhaustive()
    }
}

impl PendingHandshake {
    /// Complete the handshake with the responder's `Reply`.
    ///
    /// # Errors
    ///
    /// Returns an error when the reply names another session or node, is
    /// signed by another key, is stale, or fails authentication.
    pub fn finish(
        self,
        reply: &Reply,
        responder: &IdentityPublic,
        now_ms: i64,
    ) -> Result<Session, E2eeError> {
        if reply.v != ENVELOPE_VERSION {
            return Err(E2eeError::UnsupportedVersion(reply.v));
        }
        if reply.suite != SUITE_V1 {
            return Err(E2eeError::UnsupportedSuite(reply.suite.clone()));
        }
        let reply_session = decode_fixed::<16>("reply.session_id", &reply.session_id)?;
        if reply_session != self.session_id {
            return Err(E2eeError::WrongSession);
        }
        if reply.node_id != self.node_id {
            return Err(E2eeError::WrongNode);
        }
        if reply.responder_fingerprint != responder.fingerprint() {
            return Err(E2eeError::PanelMismatch);
        }
        check_timestamp(reply.timestamp_ms, now_ms)?;
        responder.signing().verify(
            &reply_signing_bytes(&self.hello_hash, reply),
            &reply.signature,
        )?;

        let ephemeral_public =
            decode_fixed::<32>("reply.ephemeral_x25519", &reply.ephemeral_x25519)?;
        let ephemeral_secret = X25519Secret::from(*self.ephemeral_x25519);
        let x_shared = ephemeral_secret.diffie_hellman(&X25519PublicKey::from(ephemeral_public));

        let ml_ciphertext = decode_b64("reply.ml_kem_ciphertext", &reply.ml_kem_ciphertext)?;
        let ml_ciphertext = MlKemCiphertext::try_from(ml_ciphertext.as_slice())
            .map_err(|_| E2eeError::malformed("reply.ml_kem_ciphertext", "expected 1088 bytes"))?;
        let ephemeral_ml_shared = self.ephemeral_ml_kem.decapsulate(&ml_ciphertext);

        let mut ikm = Vec::with_capacity(32 + self.long_shared.len() + 32);
        ikm.extend_from_slice(x_shared.as_bytes());
        ikm.extend_from_slice(&self.long_shared);
        ikm.extend_from_slice(ephemeral_ml_shared.as_slice());

        let mut transcript = Sha256::new();
        transcript.update(&self.hello_transcript);
        transcript.update(reply_transcript_bytes(&self.hello_hash, reply));
        let transcript_hash: [u8; 32] = transcript.finalize().into();
        let (send_key, recv_key) = derive_session_keys(&transcript_hash, &ikm, Role::Initiator)?;

        Ok(Session::new(
            self.session_id,
            self.node_id,
            Role::Initiator,
            self.local_fingerprint,
            self.peer_fingerprint,
            send_key,
            recv_key,
            now_ms,
        ))
    }
}

/// Begin a handshake as the initiator.
///
/// # Errors
///
/// Returns a key-generation, encoding, or signing error.
pub fn initiate(
    initiator: &IdentityKeypair,
    responder: &IdentityPublic,
    node_id: &str,
    now_ms: i64,
) -> Result<(Hello, PendingHandshake), E2eeError> {
    if node_id.trim().is_empty() {
        return Err(E2eeError::malformed("node_id", "must not be blank"));
    }
    let session_id = random_bytes::<16>();
    let ephemeral_x25519_bytes = Zeroizing::new(random_bytes::<32>());
    let ephemeral_x25519 = X25519Secret::from(*ephemeral_x25519_bytes);
    let ephemeral_x25519_public = X25519PublicKey::from(&ephemeral_x25519);

    let ml_seed = random_bytes::<64>();
    let ml_seed = ml_kem::Seed::try_from(ml_seed.as_slice())
        .map_err(|_| E2eeError::malformed("ml_kem.seed", "expected 64 bytes"))?;
    let ephemeral_ml_kem = DecapsulationKey::from_seed(ml_seed);
    let ephemeral_ml_public = ephemeral_ml_kem.encapsulation_key().to_bytes();

    let mut rng = rand::rng();
    let (long_ciphertext, long_shared) = responder.kem().ml_kem.encapsulate_with_rng(&mut rng);

    let session_id_b64 = encode_b64(&session_id);
    let ephemeral_x25519_b64 = encode_b64(&ephemeral_x25519_public.to_bytes());
    let ephemeral_ml_b64 = encode_b64(ephemeral_ml_public.as_slice());
    let kem_ciphertext_b64 = encode_b64(long_ciphertext.as_slice());
    let nonce_b64 = encode_b64(&random_bytes::<32>());
    let initiator_fingerprint = initiator.public().fingerprint().to_owned();

    let signing_bytes = hello_signing_fields(
        ENVELOPE_VERSION,
        SUITE_V1,
        &session_id_b64,
        node_id,
        &initiator_fingerprint,
        &ephemeral_x25519_b64,
        &ephemeral_ml_b64,
        &kem_ciphertext_b64,
        &nonce_b64,
        now_ms,
    );
    let signature = initiator.signing().sign(&signing_bytes)?;
    let hello = Hello {
        v: ENVELOPE_VERSION,
        suite: SUITE_V1.to_owned(),
        session_id: session_id_b64,
        node_id: node_id.to_owned(),
        initiator_fingerprint,
        ephemeral_x25519: ephemeral_x25519_b64,
        ephemeral_ml_kem: ephemeral_ml_b64,
        kem_ciphertext: kem_ciphertext_b64,
        nonce: nonce_b64,
        timestamp_ms: now_ms,
        signature,
    };
    let hello_transcript = hello_transcript_bytes(&hello);
    let hello_hash: [u8; 32] = Sha256::digest(&hello_transcript).into();

    let pending = PendingHandshake {
        session_id,
        node_id: node_id.to_owned(),
        local_fingerprint: initiator.public().fingerprint().to_owned(),
        peer_fingerprint: responder.fingerprint().to_owned(),
        ephemeral_x25519: ephemeral_x25519_bytes,
        ephemeral_ml_kem,
        long_shared: Zeroizing::new(long_shared.as_slice().to_vec()),
        hello_hash,
        hello_transcript,
    };
    Ok((hello, pending))
}

/// Answer a handshake as the responder, binding the session to the verified
/// initiator identity.
///
/// # Errors
///
/// Returns an error when the hello names another suite, node, or identity, is
/// stale, or fails signature verification.
pub fn respond(
    responder: &IdentityKeypair,
    initiator: &IdentityPublic,
    hello: &Hello,
    now_ms: i64,
) -> Result<(Reply, Session), E2eeError> {
    if hello.v != ENVELOPE_VERSION {
        return Err(E2eeError::UnsupportedVersion(hello.v));
    }
    if hello.suite != SUITE_V1 {
        return Err(E2eeError::UnsupportedSuite(hello.suite.clone()));
    }
    if hello.node_id.trim().is_empty() {
        return Err(E2eeError::malformed("hello.node_id", "must not be blank"));
    }
    if hello.initiator_fingerprint != initiator.fingerprint() {
        return Err(E2eeError::InvalidSignature);
    }
    check_timestamp(hello.timestamp_ms, now_ms)?;
    initiator
        .signing()
        .verify(&hello_signing_bytes(hello), &hello.signature)?;

    let session_id = decode_fixed::<16>("hello.session_id", &hello.session_id)?;
    let ephemeral_public = decode_fixed::<32>("hello.ephemeral_x25519", &hello.ephemeral_x25519)?;
    let ephemeral_ml_bytes = decode_b64("hello.ephemeral_ml_kem", &hello.ephemeral_ml_kem)?;
    let ephemeral_ml_key = ml_kem::Key::<EncapsulationKey>::try_from(ephemeral_ml_bytes.as_slice())
        .map_err(|_| E2eeError::malformed("hello.ephemeral_ml_kem", "expected 1184 bytes"))?;
    let ephemeral_ml_key = EncapsulationKey::new(&ephemeral_ml_key)
        .map_err(|_| E2eeError::malformed("hello.ephemeral_ml_kem", "invalid key"))?;

    let long_ciphertext_bytes = decode_b64("hello.kem_ciphertext", &hello.kem_ciphertext)?;
    let long_ciphertext = MlKemCiphertext::try_from(long_ciphertext_bytes.as_slice())
        .map_err(|_| E2eeError::malformed("hello.kem_ciphertext", "expected 1088 bytes"))?;
    let long_shared = responder.kem().ml_kem.decapsulate(&long_ciphertext);

    let mut rng = rand::rng();
    let (ephemeral_ciphertext, ephemeral_ml_shared) =
        ephemeral_ml_key.encapsulate_with_rng(&mut rng);

    let responder_ephemeral_bytes = Zeroizing::new(random_bytes::<32>());
    let responder_ephemeral = X25519Secret::from(*responder_ephemeral_bytes);
    let responder_ephemeral_public = X25519PublicKey::from(&responder_ephemeral);
    let x_shared = responder_ephemeral.diffie_hellman(&X25519PublicKey::from(ephemeral_public));

    let hello_transcript = hello_transcript_bytes(hello);
    let hello_hash: [u8; 32] = Sha256::digest(&hello_transcript).into();

    let responder_public = responder.public();
    let session_id_b64 = encode_b64(&session_id);
    let ephemeral_x25519_b64 = encode_b64(&responder_ephemeral_public.to_bytes());
    let ml_kem_ciphertext_b64 = encode_b64(ephemeral_ciphertext.as_slice());
    let nonce_b64 = encode_b64(&random_bytes::<32>());
    let signing_bytes = reply_signing_fields(
        &hello_hash,
        ENVELOPE_VERSION,
        SUITE_V1,
        &session_id_b64,
        &hello.node_id,
        responder_public.fingerprint(),
        &ephemeral_x25519_b64,
        &ml_kem_ciphertext_b64,
        &nonce_b64,
        now_ms,
    );
    let signature = responder.signing().sign(&signing_bytes)?;
    let reply = Reply {
        v: ENVELOPE_VERSION,
        suite: SUITE_V1.to_owned(),
        session_id: session_id_b64,
        node_id: hello.node_id.clone(),
        responder_fingerprint: responder_public.fingerprint().to_owned(),
        ephemeral_x25519: ephemeral_x25519_b64,
        ml_kem_ciphertext: ml_kem_ciphertext_b64,
        nonce: nonce_b64,
        timestamp_ms: now_ms,
        signature,
    };

    let mut ikm = Vec::with_capacity(32 + 32 + 32);
    ikm.extend_from_slice(x_shared.as_bytes());
    ikm.extend_from_slice(long_shared.as_slice());
    ikm.extend_from_slice(ephemeral_ml_shared.as_slice());

    let mut transcript = Sha256::new();
    transcript.update(&hello_transcript);
    transcript.update(reply_transcript_bytes(&hello_hash, &reply));
    let transcript_hash: [u8; 32] = transcript.finalize().into();
    let (send_key, recv_key) = derive_session_keys(&transcript_hash, &ikm, Role::Responder)?;

    let session = Session::new(
        session_id,
        hello.node_id.clone(),
        Role::Responder,
        responder_public.fingerprint().to_owned(),
        initiator.fingerprint().to_owned(),
        send_key,
        recv_key,
        now_ms,
    );
    Ok((reply, session))
}

/// One established session's directional keys and replay state.
pub struct Session {
    id: [u8; 16],
    node_id: String,
    role: Role,
    local_fingerprint: String,
    peer_fingerprint: String,
    send_key: Zeroizing<[u8; 32]>,
    recv_key: Zeroizing<[u8; 32]>,
    send_seq: AtomicU64,
    replay: Mutex<ReplayState>,
    created_at_ms: i64,
    ttl_ms: i64,
    max_messages: u64,
    max_bytes: u64,
    messages: AtomicU64,
    bytes: AtomicU64,
}

impl fmt::Debug for Session {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Session")
            .field("session_id", &encode_b64(&self.id))
            .field("node_id", &self.node_id)
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

struct ReplayState {
    window: ReplayWindow,
    request_ids: VecDeque<[u8; 16]>,
    seen: HashSet<[u8; 16]>,
}

impl ReplayState {
    fn new() -> Self {
        Self {
            window: ReplayWindow::new(),
            request_ids: VecDeque::new(),
            seen: HashSet::new(),
        }
    }

    fn check(&self, seq: u64, request_id: &[u8; 16]) -> Result<(), E2eeError> {
        let mut window = self.window.clone();
        window.accept(seq)?;
        if self.seen.contains(request_id) {
            return Err(E2eeError::ReusedRequestId);
        }
        Ok(())
    }

    fn record(&mut self, seq: u64, request_id: [u8; 16]) {
        let _ = self.window.accept(seq);
        self.seen.insert(request_id);
        self.request_ids.push_back(request_id);
        while self.request_ids.len() > usize::try_from(REPLAY_WINDOW).unwrap_or(usize::MAX) {
            if let Some(old) = self.request_ids.pop_front() {
                self.seen.remove(&old);
            }
        }
    }
}

impl Session {
    #[allow(clippy::too_many_arguments)]
    fn new(
        session_id: [u8; 16],
        node_id: String,
        role: Role,
        local_fingerprint: String,
        peer_fingerprint: String,
        send_key: [u8; 32],
        recv_key: [u8; 32],
        created_at_ms: i64,
    ) -> Self {
        Self {
            id: session_id,
            node_id,
            role,
            local_fingerprint,
            peer_fingerprint,
            send_key: Zeroizing::new(send_key),
            recv_key: Zeroizing::new(recv_key),
            send_seq: AtomicU64::new(0),
            replay: Mutex::new(ReplayState::new()),
            created_at_ms,
            ttl_ms: SESSION_TTL_MS,
            max_messages: SESSION_MAX_MESSAGES,
            max_bytes: SESSION_MAX_BYTES,
            messages: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
        }
    }

    /// Override the session TTL, message cap, and byte cap (for tests).
    #[must_use]
    pub fn with_limits(mut self, ttl_ms: i64, max_messages: u64, max_bytes: u64) -> Self {
        self.ttl_ms = ttl_ms;
        self.max_messages = max_messages;
        self.max_bytes = max_bytes;
        self
    }

    /// The session identifier bytes.
    #[must_use]
    pub fn session_id(&self) -> [u8; 16] {
        self.id
    }

    /// The session identifier, base64.
    #[must_use]
    pub fn session_id_b64(&self) -> String {
        encode_b64(&self.id)
    }

    /// The node the session is bound to.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// This side's role.
    #[must_use]
    pub fn role(&self) -> Role {
        self.role
    }

    /// This side's identity fingerprint.
    #[must_use]
    pub fn local_fingerprint(&self) -> &str {
        &self.local_fingerprint
    }

    /// The peer's identity fingerprint.
    #[must_use]
    pub fn peer_fingerprint(&self) -> &str {
        &self.peer_fingerprint
    }

    /// When the session was created, in Unix milliseconds.
    #[must_use]
    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }

    /// Whether the session has expired or reached its limits.
    #[must_use]
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms.saturating_sub(self.created_at_ms) >= self.ttl_ms
            || self.messages.load(Ordering::SeqCst) >= self.max_messages
            || self.bytes.load(Ordering::SeqCst) >= self.max_bytes
    }

    /// The next sequence number this side will use.
    #[must_use]
    pub fn next_sequence(&self) -> u64 {
        self.send_seq.load(Ordering::SeqCst) + 1
    }

    /// Seal `plaintext` for this session with `request_id`.
    ///
    /// # Errors
    ///
    /// Returns an error when the session is expired, the plaintext is too
    /// large, or encryption fails.
    pub fn seal(
        &self,
        request_id: &[u8; 16],
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<Envelope, E2eeError> {
        self.check_usable(now_ms)?;
        let seq = self.send_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let envelope = seal_envelope(
            &self.send_key,
            self.id,
            self.role.send_direction(),
            seq,
            *request_id,
            now_ms,
            plaintext,
        )?;
        self.record_usage(plaintext.len())?;
        Ok(envelope)
    }

    /// Seal `plaintext` for this session and answer with a fixed request id.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::seal`].
    pub fn seal_response(
        &self,
        request_id: &[u8; 16],
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<Envelope, E2eeError> {
        self.seal(request_id, plaintext, now_ms)
    }

    /// Open an envelope addressed to this session.
    ///
    /// # Errors
    ///
    /// Returns an error for a version, suite, session, direction, timestamp,
    /// replay, request-id, or authentication failure.
    pub fn open(&self, envelope: &Envelope, now_ms: i64) -> Result<OpenedEnvelope, E2eeError> {
        self.check_usable(now_ms)?;
        let fields: EnvelopeFields = envelope.validate()?;
        if fields.session_id != self.id {
            return Err(E2eeError::WrongSession);
        }
        if envelope.direction != self.role.recv_direction() {
            return Err(E2eeError::WrongDirection);
        }
        check_timestamp(envelope.timestamp_ms, now_ms)?;
        let mut replay = self
            .replay
            .lock()
            .map_err(|_| E2eeError::malformed("session", "replay state poisoned"))?;
        replay.check(envelope.seq, &fields.request_id)?;
        let plaintext = open_envelope(&self.recv_key, envelope, &fields)?;
        replay.record(envelope.seq, fields.request_id);
        drop(replay);
        self.record_usage(plaintext.len())?;
        Ok(OpenedEnvelope {
            request_id: fields.request_id,
            seq: envelope.seq,
            plaintext,
        })
    }

    /// Open a response envelope and require it to carry `expected_request_id`.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::RequestMismatch`] when the response answers another
    /// request, and otherwise the same errors as [`Self::open`].
    pub fn open_response(
        &self,
        envelope: &Envelope,
        expected_request_id: &[u8; 16],
        now_ms: i64,
    ) -> Result<OpenedEnvelope, E2eeError> {
        let opened = self.open(envelope, now_ms)?;
        if &opened.request_id != expected_request_id {
            return Err(E2eeError::RequestMismatch);
        }
        Ok(opened)
    }

    fn check_usable(&self, now_ms: i64) -> Result<(), E2eeError> {
        if self.is_expired(now_ms) {
            return Err(E2eeError::Expired);
        }
        Ok(())
    }

    fn record_usage(&self, bytes: usize) -> Result<(), E2eeError> {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        let messages = self.messages.fetch_add(1, Ordering::SeqCst) + 1;
        let total = self.bytes.fetch_add(bytes, Ordering::SeqCst) + bytes;
        if messages > self.max_messages || total > self.max_bytes {
            return Err(E2eeError::Expired);
        }
        Ok(())
    }
}
