//! Two-pass ML-KEM-768 handshake and HKDF-SHA-256 key schedule.

use hkdf::Hkdf;
use ml_kem::kem::{Decapsulate, Encapsulate, Kem, KeyExport};
use ml_kem::{Ciphertext, DecapsulationKey768, EncapsulationKey768, Key, MlKem768, SharedKey};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::error::EnvelopeError;
use crate::keys::{NodePublicKey, NodeStaticKey};
use crate::session::{
    DIR_NODE_TO_PANEL, DIR_PANEL_TO_NODE, DirectionState, EXPORTER_HASH_LEN, EnvelopeSession,
    SESSION_ID_LEN,
};

const LABEL_SESSION_ID: &[u8] = b"leaf node envelope v1 session id";
const LABEL_KEY: &[u8] = b"leaf node envelope v1 key";
const LABEL_IV: &[u8] = b"leaf node envelope v1 iv";

/// Which end of the connection derives the session.
#[derive(Clone, Copy)]
enum Role {
    Initiator,
    Acceptor,
}

/// The panel's first handshake message: an ephemeral ML-KEM-768 public key and
/// a ciphertext to the node's static key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeInit {
    /// Serialized ephemeral encapsulation key (1184 bytes).
    pub ephemeral_public: Vec<u8>,
    /// Ciphertext to the node's static key (1088 bytes).
    pub static_ciphertext: Vec<u8>,
}

/// The node's handshake reply: a ciphertext to the panel's ephemeral key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeReply {
    /// Ciphertext to the panel's ephemeral key (1088 bytes).
    pub ephemeral_ciphertext: Vec<u8>,
}

/// Panel-side handshake state that still holds the ephemeral secret key.
///
/// Dropping this value unfinished zeroizes the ephemeral key and the shared
/// secret it already decapsulated.
pub struct InitiatorPending {
    ephemeral_secret: DecapsulationKey768,
    static_shared: Zeroizing<[u8; 32]>,
    static_ciphertext: Vec<u8>,
    exporter_hash: [u8; EXPORTER_HASH_LEN],
}

impl Drop for InitiatorPending {
    fn drop(&mut self) {
        self.static_shared.zeroize();
        // `DecapsulationKey768` zeroizes itself on drop.
    }
}

/// Start the panel side of the handshake against the node's static public key.
///
/// # Errors
///
/// Returns [`EnvelopeError::Exporter`] when `tls_exporter` is empty.
pub fn begin_handshake(
    node_public: &NodePublicKey,
    tls_exporter: &[u8],
) -> Result<(HandshakeInit, InitiatorPending), EnvelopeError> {
    if tls_exporter.is_empty() {
        return Err(EnvelopeError::Exporter);
    }

    let (ephemeral_secret, ephemeral_public) = MlKem768::generate_keypair();
    let (static_ciphertext, mut static_shared) = node_public.encapsulate();
    let static_ciphertext_bytes = static_ciphertext.to_vec();
    let static_shared_bytes = Zeroizing::new(copy_shared(&static_shared));
    static_shared.zeroize();

    let init = HandshakeInit {
        ephemeral_public: ephemeral_public.to_bytes().to_vec(),
        static_ciphertext: static_ciphertext_bytes.clone(),
    };
    let pending = InitiatorPending {
        ephemeral_secret,
        static_shared: static_shared_bytes,
        static_ciphertext: static_ciphertext_bytes,
        exporter_hash: sha256(tls_exporter),
    };
    Ok((init, pending))
}

impl InitiatorPending {
    /// Complete the panel side of the handshake and derive the session.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError::Exporter`] when `tls_exporter` is empty or
    /// differs from the value passed to [`begin_handshake`],
    /// [`EnvelopeError::Malformed`] when the reply ciphertext has the wrong
    /// length, and [`EnvelopeError::KeySchedule`] when key derivation fails.
    pub fn finish(
        self,
        reply: &HandshakeReply,
        tls_exporter: &[u8],
    ) -> Result<EnvelopeSession, EnvelopeError> {
        if tls_exporter.is_empty() || sha256(tls_exporter) != self.exporter_hash {
            return Err(EnvelopeError::Exporter);
        }

        let ephemeral_ciphertext = parse_ciphertext(&reply.ephemeral_ciphertext)?;
        let mut ephemeral_shared = self.ephemeral_secret.decapsulate(&ephemeral_ciphertext);
        let ephemeral_shared_bytes = Zeroizing::new(copy_shared(&ephemeral_shared));
        ephemeral_shared.zeroize();

        derive_session(
            &self.static_ciphertext,
            &reply.ephemeral_ciphertext,
            tls_exporter,
            &self.static_shared,
            &ephemeral_shared_bytes,
            Role::Initiator,
        )
    }
}

/// Accept the panel's handshake on the node side and derive the session.
///
/// # Errors
///
/// Returns [`EnvelopeError::Exporter`] when `tls_exporter` is empty,
/// [`EnvelopeError::Malformed`] when a handshake field has the wrong length,
/// [`EnvelopeError::InvalidKey`] when the ephemeral public key fails the FIPS
/// 203 encapsulation key check, and [`EnvelopeError::KeySchedule`] when key
/// derivation fails.
pub fn accept_handshake(
    node_key: &NodeStaticKey,
    init: &HandshakeInit,
    tls_exporter: &[u8],
) -> Result<(HandshakeReply, EnvelopeSession), EnvelopeError> {
    if tls_exporter.is_empty() {
        return Err(EnvelopeError::Exporter);
    }

    let encoded_ephemeral: Key<EncapsulationKey768> = init
        .ephemeral_public
        .as_slice()
        .try_into()
        .map_err(|_| EnvelopeError::Malformed)?;
    let ephemeral_public =
        EncapsulationKey768::new(&encoded_ephemeral).map_err(|_| EnvelopeError::InvalidKey)?;
    let static_ciphertext = parse_ciphertext(&init.static_ciphertext)?;

    let mut static_shared = node_key.decapsulate(&static_ciphertext);
    let static_shared_bytes = Zeroizing::new(copy_shared(&static_shared));
    static_shared.zeroize();

    let (ephemeral_ciphertext, mut ephemeral_shared) = ephemeral_public.encapsulate();
    let ephemeral_shared_bytes = Zeroizing::new(copy_shared(&ephemeral_shared));
    ephemeral_shared.zeroize();

    let reply = HandshakeReply {
        ephemeral_ciphertext: ephemeral_ciphertext.to_vec(),
    };
    let session = derive_session(
        &init.static_ciphertext,
        &reply.ephemeral_ciphertext,
        tls_exporter,
        &static_shared_bytes,
        &ephemeral_shared_bytes,
        Role::Acceptor,
    )?;
    Ok((reply, session))
}

/// Parse a serialized ML-KEM-768 ciphertext, rejecting a wrong length.
fn parse_ciphertext(bytes: &[u8]) -> Result<Ciphertext<MlKem768>, EnvelopeError> {
    bytes.try_into().map_err(|_| EnvelopeError::Malformed)
}

fn copy_shared(shared: &SharedKey) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&shared[..]);
    bytes
}

fn sha256(data: &[u8]) -> [u8; EXPORTER_HASH_LEN] {
    let digest = Sha256::digest(data);
    let mut bytes = [0u8; EXPORTER_HASH_LEN];
    bytes.copy_from_slice(&digest);
    bytes
}

/// Derive the session from the two KEM ciphertexts, the TLS exporter, and the
/// two shared secrets.
fn derive_session(
    static_ciphertext: &[u8],
    ephemeral_ciphertext: &[u8],
    tls_exporter: &[u8],
    static_shared: &[u8; 32],
    ephemeral_shared: &[u8; 32],
    role: Role,
) -> Result<EnvelopeSession, EnvelopeError> {
    let mut salt_hasher = Sha256::new();
    salt_hasher.update(static_ciphertext);
    salt_hasher.update(ephemeral_ciphertext);
    salt_hasher.update(tls_exporter);
    let salt = salt_hasher.finalize();

    let mut ikm = Zeroizing::new([0u8; 64]);
    ikm[..32].copy_from_slice(static_shared);
    ikm[32..].copy_from_slice(ephemeral_shared);

    let (mut prk, hkdf) = Hkdf::<Sha256>::extract(Some(&salt[..]), &ikm[..]);
    prk.zeroize();

    let mut session_id = [0u8; SESSION_ID_LEN];
    hkdf.expand(LABEL_SESSION_ID, &mut session_id)
        .map_err(|_| EnvelopeError::KeySchedule)?;

    let mut keys = [Zeroizing::new([0u8; 32]), Zeroizing::new([0u8; 32])];
    let mut ivs = [Zeroizing::new([0u8; 12]), Zeroizing::new([0u8; 12])];
    for direction in [DIR_PANEL_TO_NODE, DIR_NODE_TO_PANEL] {
        let index = usize::from(direction);

        let mut key_info = Vec::with_capacity(LABEL_KEY.len() + 1);
        key_info.extend_from_slice(LABEL_KEY);
        key_info.push(direction);
        hkdf.expand(&key_info, &mut keys[index][..])
            .map_err(|_| EnvelopeError::KeySchedule)?;

        let mut iv_info = Vec::with_capacity(LABEL_IV.len() + 1);
        iv_info.extend_from_slice(LABEL_IV);
        iv_info.push(direction);
        hkdf.expand(&iv_info, &mut ivs[index][..])
            .map_err(|_| EnvelopeError::KeySchedule)?;
    }
    drop(hkdf);

    let exporter_hash = sha256(tls_exporter);
    let [panel_key, node_key] = keys;
    let [panel_iv, node_iv] = ivs;
    let panel_to_node = DirectionState::new(DIR_PANEL_TO_NODE, panel_key, panel_iv);
    let node_to_panel = DirectionState::new(DIR_NODE_TO_PANEL, node_key, node_iv);
    let (send, recv) = match role {
        Role::Initiator => (panel_to_node, node_to_panel),
        Role::Acceptor => (node_to_panel, panel_to_node),
    };
    Ok(EnvelopeSession::new(session_id, exporter_hash, send, recv))
}
