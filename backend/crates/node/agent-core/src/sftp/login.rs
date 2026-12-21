//! What an SFTP client presents to the node and the panel consult it triggers.

use std::fmt;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use node_protocol::session_auth::{SessionValidatePayload, SessionValidateResultPayload};

/// The SSH username and secret an SFTP client presents to the node endpoint.
///
/// The username is the panel login name `<account>@<server-uuid>`; the node
/// treats it as opaque and forwards it to the panel. The secret is the
/// panel-issued capability token, which the node verifies with public material
/// only before consulting the panel.
#[derive(Clone, PartialEq, Eq)]
pub struct SftpLoginAttempt {
    username: String,
    secret: String,
}

impl SftpLoginAttempt {
    /// Build a login attempt, refusing a blank username or secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the username or secret is
    /// blank.
    pub fn new(
        username: impl Into<String>,
        secret: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let username = username.into();
        if username.trim().is_empty() {
            return Err(DomainError::validation("username", "must not be blank"));
        }
        let secret = secret.into();
        if secret.trim().is_empty() {
            return Err(DomainError::validation("secret", "must not be blank"));
        }
        Ok(Self { username, secret })
    }

    /// The login name the client presented.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The capability token the client presented.
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.secret
    }
}

impl fmt::Debug for SftpLoginAttempt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SftpLoginAttempt")
            .field("username", &self.username)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Asks the panel, over the authenticated node channel, to validate one direct
/// SFTP login and its permission on the server bound to the capability.
///
/// The production adapter sends [`SessionValidatePayload`] as the
/// `session_validate` control message and awaits `session_validate_result`;
/// tests use a fake. The node only consults the panel after it verified the
/// capability with public material.
#[async_trait]
pub trait SftpPanelValidator: Send + Sync {
    /// Validate `request` with the panel and return its decision.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the panel cannot be reached or
    /// its answer is malformed.
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError>;
}
