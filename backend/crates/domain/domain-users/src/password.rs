//! A password, stored only as its encoded hash.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A password hash in its encoded form (`$argon2id$…`).
///
/// The value carries the encoding the hasher produced and never a plaintext
/// password. Verification lives in the `PasswordHasher` port of `app-auth`,
/// which needs the plaintext the user typed; the domain only stores the result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PasswordHash(String);

impl PasswordHash {
    /// Wrap an already encoded hash.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the encoded form is empty.
    pub fn from_encoded(encoded: impl Into<String>) -> Result<Self, DomainError> {
        let encoded = encoded.into();

        if encoded.trim().is_empty() {
            return Err(DomainError::validation("password_hash", "empty hash"));
        }

        Ok(Self(encoded))
    }

    /// Borrow the encoded hash.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PasswordHash {
    type Error = DomainError;

    fn try_from(encoded: String) -> Result<Self, Self::Error> {
        Self::from_encoded(encoded)
    }
}

impl From<PasswordHash> for String {
    fn from(hash: PasswordHash) -> Self {
        hash.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_keeps_the_encoded_form_and_never_the_password() {
        let hash = PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid encoding");

        assert_eq!(
            hash.as_str(),
            "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0"
        );
        assert!(!format!("{hash:?}").contains("hunter2"));
    }

    #[test]
    fn empty_hash_is_rejected() {
        let error = PasswordHash::from_encoded("").expect_err("an empty hash is not a hash");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }
}
