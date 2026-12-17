//! The secret-hashing port and its SHA-256 implementation.
//!
//! API-key secrets carry 256 bits of randomness, so a fast digest is safe
//! here: unlike a human password, a secret cannot be guessed at a rate a
//! slow KDF would meaningfully impede. Only the hex digest is stored.

use std::fmt::Write;

use sha2::{Digest, Sha256};

/// Hashes an API-key secret for storage and checks a presented secret.
pub trait SecretHasher: Send + Sync {
    /// The stored form of `secret`, as lowercase hex.
    fn hash(&self, secret: &str) -> String;

    /// Whether `secret` hashes to the stored `hash`.
    fn verify(&self, secret: &str, hash: &str) -> bool;
}

/// A [`SecretHasher`] backed by SHA-256, rendered as lowercase hex.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sha256SecretHasher;

impl SecretHasher for Sha256SecretHasher {
    fn hash(&self, secret: &str) -> String {
        let digest = Sha256::digest(secret.as_bytes());
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }

    fn verify(&self, secret: &str, hash: &str) -> bool {
        self.hash(secret) == hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_to_the_known_sha256_hex_digest() {
        let hasher = Sha256SecretHasher;
        assert_eq!(
            hasher.hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn verifies_only_the_matching_secret() {
        let hasher = Sha256SecretHasher;
        let stored = hasher.hash("leaf_secretvalue");
        assert!(hasher.verify("leaf_secretvalue", &stored));
        assert!(!hasher.verify("leaf_othervalue", &stored));
        assert_ne!(stored, "leaf_secretvalue");
    }
}
