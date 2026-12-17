//! The port adapters implement to store secrets encrypted at rest.

use crate::error::DomainError;

/// Encrypts and decrypts secrets stored at rest, such as passwords and keys.
pub trait SecretCipher: Send + Sync {
    /// Encrypt a plaintext secret.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    fn encrypt(&self, plaintext: &str) -> Result<String, DomainError>;

    /// Decrypt a stored ciphertext.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    fn decrypt(&self, ciphertext: &str) -> Result<String, DomainError>;
}
