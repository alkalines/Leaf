//! Authenticated encryption for secrets stored at rest.

use base64::Engine as _;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::error::DomainError;
use sha2::{Digest, Sha256};

/// XChaCha20-Poly1305 keyed from an arbitrary secret string.
///
/// The key is the SHA-256 of the secret, so any configured passphrase yields a
/// 32-byte key. A ciphertext is `base64(nonce || ciphertext || tag)`.
#[derive(Debug, Clone)]
pub struct AeadCipher {
    key: [u8; 32],
}

impl AeadCipher {
    /// Build a cipher from the configured secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the secret is blank.
    pub fn new(secret: &str) -> Result<Self, DomainError> {
        if secret.trim().is_empty() {
            return Err(DomainError::validation("secret_key", "blank"));
        }
        let digest = Sha256::digest(secret.as_bytes());
        let mut key = [0u8; 32];
        key.copy_from_slice(&digest);
        Ok(Self { key })
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&Key::from(self.key))
    }
}

impl SecretCipher for AeadCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, DomainError> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher()
            .encrypt(&nonce, plaintext.as_bytes())
            .map_err(|_| DomainError::unavailable("encrypting the secret"))?;
        let mut payload = Vec::with_capacity(nonce.len() + ciphertext.len());
        payload.extend_from_slice(&nonce);
        payload.extend_from_slice(&ciphertext);
        Ok(base64::engine::general_purpose::STANDARD.encode(payload))
    }

    fn decrypt(&self, ciphertext: &str) -> Result<String, DomainError> {
        let payload = base64::engine::general_purpose::STANDARD
            .decode(ciphertext)
            .map_err(|_| DomainError::validation("ciphertext", "malformed"))?;
        if payload.len() <= 24 {
            return Err(DomainError::validation("ciphertext", "too short"));
        }
        let (nonce, body) = payload.split_at(24);
        let plaintext = self
            .cipher()
            .decrypt(
                &XNonce::from(<[u8; 24]>::try_from(nonce).expect("24-byte nonce")),
                body,
            )
            .map_err(|_| DomainError::validation("ciphertext", "does not decrypt"))?;
        String::from_utf8(plaintext)
            .map_err(|_| DomainError::validation("ciphertext", "not valid UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_round_trips_and_the_ciphertext_hides_it() {
        let cipher = AeadCipher::new("a dev secret").expect("a valid key");

        let encrypted = cipher.encrypt("hunter2").expect("encrypts");

        assert_ne!(encrypted, "hunter2");
        assert_eq!(cipher.decrypt(&encrypted).expect("decrypts"), "hunter2");
    }

    #[test]
    fn another_key_cannot_decrypt_the_ciphertext() {
        let first = AeadCipher::new("first key").expect("valid");
        let second = AeadCipher::new("second key").expect("valid");

        let encrypted = first.encrypt("secret").expect("encrypts");

        assert!(second.decrypt(&encrypted).is_err());
    }
}
