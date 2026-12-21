//! Node static ML-KEM-768 identity keys.

use std::fmt;

use ml_kem::kem::{Decapsulate, Encapsulate, Kem, KeyExport};
use ml_kem::{
    Ciphertext, DecapsulationKey768, EncapsulationKey768, Key, MlKem768, Seed, SharedKey,
};
use zeroize::Zeroizing;

use crate::error::EnvelopeError;

/// Serialized ML-KEM-768 encapsulation key length in bytes.
pub const PUBLIC_KEY_LEN: usize = 1184;
/// ML-KEM-768 decapsulation seed length in bytes.
pub const SECRET_KEY_LEN: usize = 64;

/// The node's static ML-KEM-768 encapsulation key.
#[derive(Clone, PartialEq, Eq)]
pub struct NodePublicKey {
    key: EncapsulationKey768,
    bytes: [u8; PUBLIC_KEY_LEN],
}

impl fmt::Debug for NodePublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "NodePublicKey({PUBLIC_KEY_LEN} bytes)")
    }
}

impl NodePublicKey {
    /// Parse a serialized ML-KEM-768 encapsulation key.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError::InvalidKey`] when the bytes have the wrong
    /// length or fail the FIPS 203 encapsulation key check.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        let encoded: Key<EncapsulationKey768> =
            bytes.try_into().map_err(|_| EnvelopeError::InvalidKey)?;
        let key = EncapsulationKey768::new(&encoded).map_err(|_| EnvelopeError::InvalidKey)?;
        let mut stored = [0u8; PUBLIC_KEY_LEN];
        stored.copy_from_slice(bytes);
        Ok(Self { key, bytes: stored })
    }

    /// Borrow the serialized encapsulation key.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Encapsulate a shared secret to this key.
    pub(crate) fn encapsulate(&self) -> (Ciphertext<MlKem768>, SharedKey) {
        self.key.encapsulate()
    }
}

/// The node's static ML-KEM-768 decapsulation key.
///
/// The key never renders through [`fmt::Debug`], zeroizes on drop, and exports
/// only its 64-byte seed wrapped in [`Zeroizing`].
pub struct NodeStaticKey {
    decapsulation: DecapsulationKey768,
}

impl fmt::Debug for NodeStaticKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NodeStaticKey(<redacted>)")
    }
}

impl NodeStaticKey {
    /// Generate a fresh keypair from the operating system RNG.
    #[must_use]
    pub fn generate() -> Self {
        let (decapsulation, _encapsulation) = MlKem768::generate_keypair();
        Self { decapsulation }
    }

    /// Rebuild the key from its 64-byte ML-KEM-768 seed.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError::InvalidKey`] when `bytes` is not 64 bytes long.
    pub fn from_secret_bytes(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        let seed: Seed = bytes.try_into().map_err(|_| EnvelopeError::InvalidKey)?;
        Ok(Self {
            decapsulation: DecapsulationKey768::from_seed(seed),
        })
    }

    /// Export the 64-byte seed that reconstructs this key.
    ///
    /// The key is only ever built from a seed (or generated from one), so the
    /// seed is always available.
    #[must_use]
    pub fn secret_bytes(&self) -> Zeroizing<Vec<u8>> {
        self.decapsulation.to_seed().map_or_else(
            || Zeroizing::new(Vec::new()),
            |seed| Zeroizing::new(seed.to_vec()),
        )
    }

    /// Derive the public key that matches this static key.
    #[must_use]
    pub fn public_key(&self) -> NodePublicKey {
        let encapsulation = self.decapsulation.encapsulation_key();
        let encoded = encapsulation.to_bytes();
        let mut bytes = [0u8; PUBLIC_KEY_LEN];
        bytes.copy_from_slice(&encoded);
        NodePublicKey {
            key: encapsulation.clone(),
            bytes,
        }
    }

    /// Decapsulate a ciphertext addressed to this static key.
    pub(crate) fn decapsulate(&self, ciphertext: &Ciphertext<MlKem768>) -> SharedKey {
        self.decapsulation.decapsulate(ciphertext)
    }
}
