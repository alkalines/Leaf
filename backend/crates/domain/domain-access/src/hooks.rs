//! Ports the access services call out through: revoking file transfer sessions
//! and recording access changes.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

/// Revokes a user's SFTP access on one server.
///
/// The adapter invalidates every active SFTP session of the account and
/// deletes its stored SFTP credentials, so the user has to generate fresh
/// credentials before connecting again. A no-op fake records the calls in
/// tests.
#[async_trait]
pub trait SftpRevoker: Send + Sync {
    /// Revoke every active SFTP session of `user_id` on `server_id` and
    /// invalidate its stored credentials.
    async fn revoke_sftp(&self, server_id: ServerId, user_id: UserId) -> Result<(), DomainError>;
}

/// One recorded access change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessEvent {
    /// The event name, for example `server:subuser.update`.
    pub event: String,
    /// The account that made the change.
    pub actor_id: UserId,
    /// The account the change concerns.
    pub subject_user_id: UserId,
    /// The server the change concerns.
    pub server_id: ServerId,
    /// The resulting server permissions.
    pub permissions: Vec<String>,
    /// The previous permissions, when the change replaced a set.
    pub previous_permissions: Option<Vec<String>>,
}

/// Records access changes such as subuser creation, updates, and removal.
///
/// The panel's activity adapter implements this port; the fake keeps records in
/// memory so tests can assert what was logged.
#[async_trait]
pub trait AccessEvents: Send + Sync {
    /// Record one access event.
    async fn record(&self, event: &AccessEvent) -> Result<(), DomainError>;
}
