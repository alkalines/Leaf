//! Resolving an SFTP login account to a panel user.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::account::SftpAccount;

/// The panel user an SFTP login account belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SftpIdentity {
    user_id: UserId,
}

impl SftpIdentity {
    /// Pair a resolved user with its identity.
    #[must_use]
    pub fn new(user_id: UserId) -> Self {
        Self { user_id }
    }

    /// The panel user the account names.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }
}

/// Resolves the panel account an SFTP login names.
///
/// The production adapter looks the account up in the panel's accounts and
/// refuses disabled users; tests use a fake. The capability token is verified
/// separately by the node with public material only, so this port answers
/// "which panel user is this login account" and never trusts the client.
#[async_trait]
pub trait SftpAuthenticator: Send + Sync {
    /// Resolve `account` to its panel user.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] or [`DomainError::NotFound`] when the
    /// account is unknown or disabled, and propagates storage failures.
    async fn authenticate(&self, account: &SftpAccount) -> Result<SftpIdentity, DomainError>;
}
