//! A registered passkey credential for a user.

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{PasskeyId, UserId};
use serde::{Deserialize, Serialize};

/// A passkey, as stored: the serialized credential the WebAuthn engine
/// produced at registration. The engine owns the format; the domain only
/// bounds it (non-empty name and credential).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyCredential {
    id: PasskeyId,
    user_id: UserId,
    name: String,
    credential: String,
    created_at: Timestamp,
}

impl PasskeyCredential {
    /// Build a stored passkey.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` for a blank name or credential.
    pub fn new(
        id: PasskeyId,
        user_id: UserId,
        name: impl Into<String>,
        credential: impl Into<String>,
        created_at: Timestamp,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        let credential = credential.into();
        if credential.trim().is_empty() {
            return Err(DomainError::validation("credential", "blank"));
        }
        Ok(Self {
            id,
            user_id,
            name,
            credential,
            created_at,
        })
    }

    /// The passkey identifier.
    #[must_use]
    pub fn id(&self) -> PasskeyId {
        self.id
    }

    /// The owning account.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The user-chosen label.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The serialized credential, owned by the WebAuthn engine format.
    #[must_use]
    pub fn credential(&self) -> &str {
        &self.credential
    }

    /// Replace the serialized credential (its counter moves at sign-in).
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` for a blank credential.
    pub fn set_credential(&mut self, credential: impl Into<String>) -> Result<(), DomainError> {
        let credential = credential.into();
        if credential.trim().is_empty() {
            return Err(DomainError::validation("credential", "blank"));
        }
        self.credential = credential;
        Ok(())
    }

    /// When the passkey was registered.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }
}
