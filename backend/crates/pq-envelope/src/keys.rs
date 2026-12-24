//! Long-term hybrid identity keys: Ed25519 + ML-DSA-65 signatures and
//! X25519 + ML-KEM-768 key encapsulation.

use std::fmt;

use chacha20poly1305::aead::{Aead, KeyInit as AeadKeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use ed25519_dalek::{Signature as Ed25519Signature, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use ml_dsa::{MlDsa65, Signature as MlDsaSignature};
use ml_kem::ml_kem_768::{Ciphertext as MlKemCiphertext, DecapsulationKey, EncapsulationKey};
use ml_kem::{Decapsulate as _, Encapsulate as _, KeyExport as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519Secret};
use zeroize::Zeroizing;

use crate::{
    E2eeError, ENVELOPE_VERSION, SUITE_V1, decode_b64, decode_fixed, encode_b64, push_field,
    push_u64, random_bytes,
};

const ED25519_PUBLIC_LEN: usize = 32;
const ED25519_SIGNATURE_LEN: usize = 64;
const ML_DSA_SIGNATURE_LEN: usize = 3_309;
const ML_KEM_PUBLIC_LEN: usize = 1_184;
const ML_KEM_SEED_LEN: usize = 64;

/// A hybrid signature: Ed25519 and ML-DSA-65, both required to verify.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HybridSignature {
    ed25519: [u8; ED25519_SIGNATURE_LEN],
    ml_dsa: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct SignatureWire {
    ed25519: String,
    ml_dsa: String,
}

impl Serialize for HybridSignature {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SignatureWire {
            ed25519: encode_b64(&self.ed25519),
            ml_dsa: encode_b64(&self.ml_dsa),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HybridSignature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = SignatureWire::deserialize(deserializer)?;
        let ed25519 = decode_fixed::<ED25519_SIGNATURE_LEN>("signature.ed25519", &wire.ed25519)
            .map_err(serde::de::Error::custom)?;
        let ml_dsa =
            decode_b64("signature.ml_dsa", &wire.ml_dsa).map_err(serde::de::Error::custom)?;
        if ml_dsa.len() != ML_DSA_SIGNATURE_LEN {
            return Err(serde::de::Error::custom(format!(
                "signature.ml_dsa must be {ML_DSA_SIGNATURE_LEN} bytes"
            )));
        }
        Ok(Self { ed25519, ml_dsa })
    }
}

impl HybridSignature {
    fn from_parts(ed25519: [u8; ED25519_SIGNATURE_LEN], ml_dsa: Vec<u8>) -> Self {
        Self { ed25519, ml_dsa }
    }

    pub(crate) fn canonical_bytes(&self, buffer: &mut Vec<u8>) {
        push_field(buffer, &self.ed25519);
        push_field(buffer, &self.ml_dsa);
    }

    fn ml_dsa_signature(&self) -> Result<MlDsaSignature<MlDsa65>, E2eeError> {
        MlDsaSignature::<MlDsa65>::try_from(self.ml_dsa.as_slice())
            .map_err(|_| E2eeError::malformed("signature.ml_dsa", "invalid signature encoding"))
    }

    fn ed25519_signature(&self) -> Result<Ed25519Signature, E2eeError> {
        Ed25519Signature::from_slice(&self.ed25519)
            .map_err(|_| E2eeError::malformed("signature.ed25519", "invalid signature encoding"))
    }
}

/// A long-term hybrid signing keypair.
#[derive(Clone)]
pub struct HybridSigningKey {
    ed25519: SigningKey,
    ml_dsa: ml_dsa::SigningKey<MlDsa65>,
}

impl fmt::Debug for HybridSigningKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HybridSigningKey")
            .finish_non_exhaustive()
    }
}

impl HybridSigningKey {
    /// Generate a fresh signing keypair.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::Malformed`] only when a generated seed has the wrong
    /// size, which cannot happen with fixed arrays.
    pub fn generate() -> Result<Self, E2eeError> {
        let ed_seed = random_bytes::<32>();
        let ml_seed = random_bytes::<32>();
        Self::from_seeds(&ed_seed, &ml_seed)
    }

    fn from_seeds(ed_seed: &[u8; 32], ml_seed: &[u8; 32]) -> Result<Self, E2eeError> {
        let ml_seed = ml_dsa::Seed::try_from(ml_seed.as_slice())
            .map_err(|_| E2eeError::malformed("ml_dsa.seed", "expected 32 bytes"))?;
        Ok(Self {
            ed25519: SigningKey::from_bytes(ed_seed),
            ml_dsa: ml_dsa::SigningKey::from_seed(&ml_seed),
        })
    }

    /// The public verifying key.
    #[must_use]
    pub fn verifying_key(&self) -> HybridVerifyingKey {
        use ml_dsa::Keypair as _;
        HybridVerifyingKey {
            ed25519: self.ed25519.verifying_key(),
            ml_dsa: self.ml_dsa.verifying_key(),
        }
    }

    /// Sign `message` with both algorithms.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::InvalidSignature`] when the ML-DSA signer fails.
    pub fn sign(&self, message: &[u8]) -> Result<HybridSignature, E2eeError> {
        let ed25519 = ed25519_dalek::Signer::sign(&self.ed25519, message).to_bytes();
        let ml_dsa = ml_dsa::Signer::try_sign(&self.ml_dsa, message)
            .map_err(|_| E2eeError::InvalidSignature)?
            .encode()
            .as_slice()
            .to_vec();
        Ok(HybridSignature::from_parts(ed25519, ml_dsa))
    }

    fn secret_seeds(&self) -> ([u8; 32], [u8; 32]) {
        (self.ed25519.to_bytes(), self.ml_dsa.to_seed().into())
    }
}

/// The public half of a hybrid signing keypair.
#[derive(Clone, Debug)]
pub struct HybridVerifyingKey {
    ed25519: VerifyingKey,
    ml_dsa: ml_dsa::VerifyingKey<MlDsa65>,
}

impl PartialEq for HybridVerifyingKey {
    fn eq(&self, other: &Self) -> bool {
        self.ed25519 == other.ed25519 && self.ml_dsa.encode() == other.ml_dsa.encode()
    }
}

impl Eq for HybridVerifyingKey {}

#[derive(Serialize, Deserialize)]
struct VerifyingKeyWire {
    ed25519: String,
    ml_dsa: String,
}

impl Serialize for HybridVerifyingKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        VerifyingKeyWire {
            ed25519: encode_b64(&self.ed25519.to_bytes()),
            ml_dsa: encode_b64(self.ml_dsa.encode().as_slice()),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HybridVerifyingKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = VerifyingKeyWire::deserialize(deserializer)?;
        let ed = decode_fixed::<ED25519_PUBLIC_LEN>("signing.ed25519", &wire.ed25519)
            .map_err(serde::de::Error::custom)?;
        let ed25519 = VerifyingKey::from_bytes(&ed).map_err(serde::de::Error::custom)?;
        let ml_bytes =
            decode_b64("signing.ml_dsa", &wire.ml_dsa).map_err(serde::de::Error::custom)?;
        let encoded = ml_dsa::EncodedVerifyingKey::<MlDsa65>::try_from(ml_bytes.as_slice())
            .map_err(|_| serde::de::Error::custom("signing.ml_dsa has the wrong length"))?;
        Ok(Self {
            ed25519,
            ml_dsa: ml_dsa::VerifyingKey::decode(&encoded),
        })
    }
}

impl HybridVerifyingKey {
    /// Verify a hybrid signature; both algorithms must accept `message`.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::InvalidSignature`] when either half fails.
    pub fn verify(&self, message: &[u8], signature: &HybridSignature) -> Result<(), E2eeError> {
        let ed_signature = signature.ed25519_signature()?;
        self.ed25519
            .verify_strict(message, &ed_signature)
            .map_err(|_| E2eeError::InvalidSignature)?;
        let ml_signature = signature.ml_dsa_signature()?;
        ml_dsa::Verifier::verify(&self.ml_dsa, message, &ml_signature)
            .map_err(|_| E2eeError::InvalidSignature)
    }

    fn canonical_bytes(&self, buffer: &mut Vec<u8>) {
        push_field(buffer, &self.ed25519.to_bytes());
        push_field(buffer, self.ml_dsa.encode().as_slice());
    }
}

/// A hybrid KEM ciphertext plus the ephemeral X25519 public key needed to
/// decapsulate it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HybridKemCiphertext {
    /// Ephemeral X25519 public key.
    pub ephemeral_x25519: [u8; 32],
    /// ML-KEM-768 ciphertext.
    pub ml_kem: Vec<u8>,
}

/// A long-term hybrid KEM keypair.
#[derive(Clone)]
pub struct HybridKemKeypair {
    pub(crate) x25519: X25519Secret,
    pub(crate) ml_kem: DecapsulationKey,
}

impl fmt::Debug for HybridKemKeypair {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HybridKemKeypair")
            .finish_non_exhaustive()
    }
}

impl HybridKemKeypair {
    /// Generate a fresh KEM keypair.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::Malformed`] when the generated ML-KEM seed cannot be
    /// decoded, which cannot happen with fixed arrays.
    pub fn generate() -> Result<Self, E2eeError> {
        let x25519_bytes = random_bytes::<32>();
        let ml_seed = random_bytes::<ML_KEM_SEED_LEN>();
        Self::from_secrets(&x25519_bytes, &ml_seed)
    }

    fn from_secrets(
        x25519_bytes: &[u8; 32],
        ml_seed: &[u8; ML_KEM_SEED_LEN],
    ) -> Result<Self, E2eeError> {
        let seed = ml_kem::Seed::try_from(ml_seed.as_slice())
            .map_err(|_| E2eeError::malformed("ml_kem.seed", "expected 64 bytes"))?;
        Ok(Self {
            x25519: X25519Secret::from(*x25519_bytes),
            ml_kem: DecapsulationKey::from_seed(seed),
        })
    }

    /// The public encapsulation key.
    #[must_use]
    pub fn public(&self) -> HybridKemPublicKey {
        HybridKemPublicKey {
            x25519: X25519PublicKey::from(&self.x25519),
            ml_kem: self.ml_kem.encapsulation_key().clone(),
        }
    }

    /// Encapsulate a fresh shared secret to `recipient`.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::Malformed`] when the recipient key cannot be encoded.
    pub fn encapsulate(
        recipient: &HybridKemPublicKey,
    ) -> Result<(HybridKemCiphertext, Zeroizing<Vec<u8>>), E2eeError> {
        let ephemeral_bytes = Zeroizing::new(random_bytes::<32>());
        let ephemeral = X25519Secret::from(*ephemeral_bytes);
        let ephemeral_public = X25519PublicKey::from(&ephemeral);
        let x_shared = ephemeral.diffie_hellman(&recipient.x25519);

        let mut rng = rand::rng();
        let (ciphertext, ml_shared) = recipient.ml_kem.encapsulate_with_rng(&mut rng);

        let mut shared = Vec::with_capacity(32 + 32);
        shared.extend_from_slice(x_shared.as_bytes());
        shared.extend_from_slice(ml_shared.as_slice());
        Ok((
            HybridKemCiphertext {
                ephemeral_x25519: ephemeral_public.to_bytes(),
                ml_kem: ciphertext.as_slice().to_vec(),
            },
            Zeroizing::new(shared),
        ))
    }

    /// Decapsulate a ciphertext created by [`Self::encapsulate`].
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::Malformed`] when the ciphertext has the wrong size.
    pub fn decapsulate(
        &self,
        ciphertext: &HybridKemCiphertext,
    ) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
        let ephemeral_public = X25519PublicKey::from(ciphertext.ephemeral_x25519);
        let x_shared = self.x25519.diffie_hellman(&ephemeral_public);
        let ml_ciphertext = MlKemCiphertext::try_from(ciphertext.ml_kem.as_slice())
            .map_err(|_| E2eeError::malformed("ml_kem.ciphertext", "expected 1088 bytes"))?;
        let ml_shared = self.ml_kem.decapsulate(&ml_ciphertext);
        let mut shared = Vec::with_capacity(32 + 32);
        shared.extend_from_slice(x_shared.as_bytes());
        shared.extend_from_slice(ml_shared.as_slice());
        Ok(Zeroizing::new(shared))
    }

    fn secret_material(&self) -> Result<Vec<u8>, E2eeError> {
        let x = self.x25519.to_bytes();
        let seed = self
            .ml_kem
            .to_seed()
            .ok_or_else(|| E2eeError::InvalidSecret("ML-KEM seed unavailable".to_owned()))?;
        let mut material = Vec::with_capacity(32 + ML_KEM_SEED_LEN);
        material.extend_from_slice(&x);
        material.extend_from_slice(seed.as_slice());
        Ok(material)
    }
}

/// The public half of a hybrid KEM keypair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HybridKemPublicKey {
    pub(crate) x25519: X25519PublicKey,
    pub(crate) ml_kem: EncapsulationKey,
}

#[derive(Serialize, Deserialize)]
struct KemPublicWire {
    x25519: String,
    ml_kem: String,
}

impl Serialize for HybridKemPublicKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        KemPublicWire {
            x25519: encode_b64(&self.x25519.to_bytes()),
            ml_kem: encode_b64(self.ml_kem.to_bytes().as_slice()),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HybridKemPublicKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = KemPublicWire::deserialize(deserializer)?;
        let x = decode_fixed::<32>("kem.x25519", &wire.x25519).map_err(serde::de::Error::custom)?;
        let ml_bytes = decode_b64("kem.ml_kem", &wire.ml_kem).map_err(serde::de::Error::custom)?;
        if ml_bytes.len() != ML_KEM_PUBLIC_LEN {
            return Err(serde::de::Error::custom(format!(
                "kem.ml_kem must be {ML_KEM_PUBLIC_LEN} bytes"
            )));
        }
        let key = ml_kem::Key::<EncapsulationKey>::try_from(ml_bytes.as_slice())
            .map_err(|_| serde::de::Error::custom("kem.ml_kem has the wrong length"))?;
        let ml_kem = EncapsulationKey::new(&key)
            .map_err(|_| serde::de::Error::custom("invalid ML-KEM encapsulation key"))?;
        Ok(Self {
            x25519: X25519PublicKey::from(x),
            ml_kem,
        })
    }
}

impl HybridKemPublicKey {
    fn canonical_bytes(&self, buffer: &mut Vec<u8>) {
        push_field(buffer, &self.x25519.to_bytes());
        push_field(buffer, self.ml_kem.to_bytes().as_slice());
    }
}

/// A principal's long-term identity: hybrid signing and KEM keypairs.
#[derive(Clone)]
pub struct IdentityKeypair {
    signing: HybridSigningKey,
    kem: HybridKemKeypair,
}

impl fmt::Debug for IdentityKeypair {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IdentityKeypair")
            .finish_non_exhaustive()
    }
}

impl IdentityKeypair {
    /// Generate a fresh identity.
    ///
    /// # Errors
    ///
    /// Returns a key-generation error from the hybrid primitives.
    pub fn generate() -> Result<Self, E2eeError> {
        Ok(Self {
            signing: HybridSigningKey::generate()?,
            kem: HybridKemKeypair::generate()?,
        })
    }

    /// The public identity and its fingerprint.
    #[must_use]
    pub fn public(&self) -> IdentityPublic {
        IdentityPublic::new(self.signing.verifying_key(), self.kem.public())
    }

    /// The signing key.
    #[must_use]
    pub fn signing(&self) -> &HybridSigningKey {
        &self.signing
    }

    /// The KEM keypair.
    #[must_use]
    pub fn kem(&self) -> &HybridKemKeypair {
        &self.kem
    }

    /// Serialize the private identity for owner-only disk storage.
    ///
    /// This representation is never exposed by an API, a database row, a log,
    /// or a node configuration.
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::InvalidSecret`] when the KEM seed is unavailable.
    pub fn encode_secret(&self) -> Result<String, E2eeError> {
        let (ed_seed, ml_seed) = self.signing.secret_seeds();
        let kem = self.kem.secret_material()?;
        let wire = SecretIdentityWire {
            v: ENVELOPE_VERSION,
            suite: SUITE_V1.to_owned(),
            signing_ed25519: encode_b64(&ed_seed),
            signing_ml_dsa: encode_b64(&ml_seed),
            kem_x25519: encode_b64(&kem[..32]),
            kem_ml_kem_seed: encode_b64(&kem[32..]),
        };
        serde_json::to_string(&wire).map_err(|error| E2eeError::InvalidSecret(error.to_string()))
    }

    /// Decode a private identity written by [`Self::encode_secret`].
    ///
    /// # Errors
    ///
    /// Returns [`E2eeError::InvalidSecret`] when the document is malformed.
    pub fn from_secret(text: &str) -> Result<Self, E2eeError> {
        let wire: SecretIdentityWire = serde_json::from_str(text)
            .map_err(|error| E2eeError::InvalidSecret(error.to_string()))?;
        if wire.v != ENVELOPE_VERSION || wire.suite != SUITE_V1 {
            return Err(E2eeError::InvalidSecret(
                "unsupported identity document version or suite".to_owned(),
            ));
        }
        let ed_seed = decode_fixed::<32>("secret.signing_ed25519", &wire.signing_ed25519)
            .map_err(|error| E2eeError::InvalidSecret(error.to_string()))?;
        let ml_seed = decode_fixed::<32>("secret.signing_ml_dsa", &wire.signing_ml_dsa)
            .map_err(|error| E2eeError::InvalidSecret(error.to_string()))?;
        let x25519 = decode_fixed::<32>("secret.kem_x25519", &wire.kem_x25519)
            .map_err(|error| E2eeError::InvalidSecret(error.to_string()))?;
        let ml_kem_seed =
            decode_fixed::<ML_KEM_SEED_LEN>("secret.kem_ml_kem_seed", &wire.kem_ml_kem_seed)
                .map_err(|error| E2eeError::InvalidSecret(error.to_string()))?;
        Ok(Self {
            signing: HybridSigningKey::from_seeds(&ed_seed, &ml_seed)?,
            kem: HybridKemKeypair::from_secrets(&x25519, &ml_kem_seed)?,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct SecretIdentityWire {
    v: u8,
    suite: String,
    signing_ed25519: String,
    signing_ml_dsa: String,
    kem_x25519: String,
    kem_ml_kem_seed: String,
}

/// A public identity: both verifying keys and their fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityPublic {
    signing: HybridVerifyingKey,
    kem: HybridKemPublicKey,
    fingerprint: String,
}

#[derive(Serialize, Deserialize)]
struct IdentityPublicWire {
    signing: HybridVerifyingKey,
    kem: HybridKemPublicKey,
    fingerprint: String,
}

impl IdentityPublic {
    /// Build a public identity and compute its fingerprint.
    #[must_use]
    pub fn new(signing: HybridVerifyingKey, kem: HybridKemPublicKey) -> Self {
        let mut digest = Sha256::new();
        digest.update(b"leaf/e2ee/v1/identity");
        let mut canonical = Vec::new();
        signing.canonical_bytes(&mut canonical);
        kem.canonical_bytes(&mut canonical);
        digest.update(&canonical);
        let fingerprint = hex::encode(digest.finalize());
        Self {
            signing,
            kem,
            fingerprint,
        }
    }

    /// The signing verifying key.
    #[must_use]
    pub fn signing(&self) -> &HybridVerifyingKey {
        &self.signing
    }

    /// The KEM encapsulation key.
    #[must_use]
    pub fn kem(&self) -> &HybridKemPublicKey {
        &self.kem
    }

    /// The SHA-256 fingerprint of the public keys.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Recompute the fingerprint from the keys.
    #[must_use]
    pub fn computed_fingerprint(&self) -> String {
        Self::new(self.signing.clone(), self.kem.clone()).fingerprint
    }
}

impl Serialize for IdentityPublic {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        IdentityPublicWire {
            signing: self.signing.clone(),
            kem: self.kem.clone(),
            fingerprint: self.fingerprint.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for IdentityPublic {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = IdentityPublicWire::deserialize(deserializer)?;
        let identity = Self::new(wire.signing, wire.kem);
        if identity.fingerprint != wire.fingerprint {
            return Err(serde::de::Error::custom(
                "the panel or node identity fingerprint does not match its public keys",
            ));
        }
        Ok(identity)
    }
}

/// A node identity binding signed by the panel identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeBinding {
    /// Format version.
    pub v: u8,
    /// The node the binding names.
    pub node_id: String,
    /// The node's public identity.
    pub identity: IdentityPublic,
    /// When the panel signed the binding, in Unix milliseconds.
    pub issued_at_ms: i64,
    /// The panel's hybrid signature over the binding.
    pub signature: HybridSignature,
}

fn binding_bytes(node_id: &str, identity: &IdentityPublic, issued_at_ms: i64) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_field(&mut bytes, b"leaf/e2ee/v1/node-binding");
    push_field(&mut bytes, node_id.as_bytes());
    identity.signing.canonical_bytes(&mut bytes);
    identity.kem.canonical_bytes(&mut bytes);
    push_field(&mut bytes, identity.fingerprint().as_bytes());
    push_u64(&mut bytes, issued_at_ms.cast_unsigned());
    bytes
}

/// Sign a node's public identity with the panel identity.
///
/// # Errors
///
/// Returns a signing error from the hybrid signer.
pub fn sign_node_binding(
    panel: &IdentityKeypair,
    node_id: &str,
    identity: &IdentityPublic,
    issued_at_ms: i64,
) -> Result<NodeBinding, E2eeError> {
    if node_id.trim().is_empty() {
        return Err(E2eeError::malformed("node_id", "must not be blank"));
    }
    let signature = panel
        .signing()
        .sign(&binding_bytes(node_id, identity, issued_at_ms))?;
    Ok(NodeBinding {
        v: ENVELOPE_VERSION,
        node_id: node_id.to_owned(),
        identity: identity.clone(),
        issued_at_ms,
        signature,
    })
}

/// Verify a node identity binding against the pinned panel identity.
///
/// # Errors
///
/// Returns [`E2eeError::InvalidBinding`] when the version, node id, fingerprint,
/// or signature does not match.
pub fn verify_node_binding(panel: &IdentityPublic, binding: &NodeBinding) -> Result<(), E2eeError> {
    if binding.v != ENVELOPE_VERSION {
        return Err(E2eeError::InvalidBinding(format!(
            "unsupported binding version {}",
            binding.v
        )));
    }
    if binding.node_id.trim().is_empty() {
        return Err(E2eeError::InvalidBinding(
            "the binding has no node id".to_owned(),
        ));
    }
    if binding.identity.fingerprint() != binding.identity.computed_fingerprint() {
        return Err(E2eeError::InvalidBinding(
            "the node fingerprint does not match its public keys".to_owned(),
        ));
    }
    panel
        .signing()
        .verify(
            &binding_bytes(&binding.node_id, &binding.identity, binding.issued_at_ms),
            &binding.signature,
        )
        .map_err(|_| {
            E2eeError::InvalidBinding(
                "the binding signature does not verify with the pinned panel identity".to_owned(),
            )
        })
}

/// A bootstrap message sealed to a principal's long-term hybrid KEM key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SealedBootstrap {
    /// Format version.
    pub v: u8,
    /// Suite identifier.
    pub suite: String,
    /// Ephemeral X25519 public key, base64.
    pub ephemeral_x25519: String,
    /// ML-KEM-768 ciphertext, base64.
    pub ml_kem_ciphertext: String,
    /// AEAD nonce, base64.
    pub nonce: String,
    /// AEAD ciphertext, base64.
    pub ciphertext: String,
}

fn bootstrap_aad(
    purpose: &str,
    ephemeral_x25519: &str,
    ml_kem_ciphertext: &str,
    nonce: &str,
) -> Vec<u8> {
    let mut aad = Vec::new();
    push_field(&mut aad, b"leaf/e2ee/v1/bootstrap");
    push_field(&mut aad, purpose.as_bytes());
    push_field(&mut aad, &[ENVELOPE_VERSION]);
    push_field(&mut aad, SUITE_V1.as_bytes());
    push_field(&mut aad, ephemeral_x25519.as_bytes());
    push_field(&mut aad, ml_kem_ciphertext.as_bytes());
    push_field(&mut aad, nonce.as_bytes());
    aad
}

fn derive_bootstrap_key(shared: &[u8], purpose: &str) -> Result<[u8; 32], E2eeError> {
    let hkdf = Hkdf::<Sha256>::new(Some(purpose.as_bytes()), shared);
    let mut key = [0u8; 32];
    hkdf.expand(b"leaf/e2ee/v1/bootstrap-key", &mut key)
        .map_err(|_| E2eeError::malformed("bootstrap", "key derivation failed"))?;
    Ok(key)
}

/// Seal `plaintext` to `recipient`'s long-term hybrid KEM key.
///
/// # Errors
///
/// Returns an encapsulation or encryption error.
pub fn seal_bootstrap(
    recipient: &HybridKemPublicKey,
    purpose: &str,
    plaintext: &[u8],
) -> Result<SealedBootstrap, E2eeError> {
    let (ciphertext, shared) = HybridKemKeypair::encapsulate(recipient)?;
    let key = Zeroizing::new(derive_bootstrap_key(&shared, purpose)?);
    let nonce_bytes = random_bytes::<12>();
    let nonce = Nonce::from(nonce_bytes);
    let ephemeral_x25519 = encode_b64(&ciphertext.ephemeral_x25519);
    let ml_kem_ciphertext = encode_b64(&ciphertext.ml_kem);
    let nonce_text = encode_b64(&nonce_bytes);
    let aad = bootstrap_aad(purpose, &ephemeral_x25519, &ml_kem_ciphertext, &nonce_text);
    let cipher = ChaCha20Poly1305::new(&chacha20poly1305::Key::from(*key));
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| E2eeError::DecryptionFailed)?;
    Ok(SealedBootstrap {
        v: ENVELOPE_VERSION,
        suite: SUITE_V1.to_owned(),
        ephemeral_x25519,
        ml_kem_ciphertext,
        nonce: nonce_text,
        ciphertext: encode_b64(&sealed),
    })
}

/// Open a bootstrap message sealed to `keypair`.
///
/// # Errors
///
/// Returns a version, suite, encoding, or authentication error.
pub fn open_bootstrap(
    keypair: &HybridKemKeypair,
    purpose: &str,
    sealed: &SealedBootstrap,
) -> Result<Vec<u8>, E2eeError> {
    if sealed.v != ENVELOPE_VERSION {
        return Err(E2eeError::UnsupportedVersion(sealed.v));
    }
    if sealed.suite != SUITE_V1 {
        return Err(E2eeError::UnsupportedSuite(sealed.suite.clone()));
    }
    let ephemeral_x25519 =
        decode_fixed::<32>("bootstrap.ephemeral_x25519", &sealed.ephemeral_x25519)?;
    let ml_kem = decode_b64("bootstrap.ml_kem_ciphertext", &sealed.ml_kem_ciphertext)?;
    let nonce_bytes = decode_fixed::<12>("bootstrap.nonce", &sealed.nonce)?;
    let ciphertext = decode_b64("bootstrap.ciphertext", &sealed.ciphertext)?;
    let shared = keypair.decapsulate(&HybridKemCiphertext {
        ephemeral_x25519,
        ml_kem,
    })?;
    let key = Zeroizing::new(derive_bootstrap_key(&shared, purpose)?);
    let aad = bootstrap_aad(
        purpose,
        &sealed.ephemeral_x25519,
        &sealed.ml_kem_ciphertext,
        &sealed.nonce,
    );
    let cipher = ChaCha20Poly1305::new(&chacha20poly1305::Key::from(*key));
    cipher
        .decrypt(
            &Nonce::from(nonce_bytes),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| E2eeError::DecryptionFailed)
}

/// Derive the node's data-port ticket key from its identity secret material.
///
/// # Errors
///
/// Returns an error when the identity's KEM seed is unavailable.
pub fn derive_node_ticket_key(identity: &IdentityKeypair) -> Result<[u8; 32], E2eeError> {
    let material = identity.kem().secret_material()?;
    let hkdf = Hkdf::<Sha256>::new(None, &material);
    let mut key = [0u8; 32];
    hkdf.expand(b"leaf/node-ticket/v1", &mut key)
        .map_err(|_| E2eeError::malformed("node-ticket", "key derivation failed"))?;
    Ok(key)
}
