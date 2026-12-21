//! Resolving a user's access to a server for an SFTP session.

use async_trait::async_trait;
use domain_access::ServerAccess;
use domain_servers::Server;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

/// Resolves the authenticated user's [`ServerAccess`] for one server.
///
/// The production adapter builds the access from stored ownership,
/// organization membership, node scope, subuser grants, and demo mode, so the
/// SFTP service never trusts a client-supplied owner id. Tests return a
/// prebuilt [`ServerAccess`].
#[async_trait]
pub trait SftpAccessResolver: Send + Sync {
    /// The user's access to `server`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server is invisible to the
    /// user and propagates storage failures.
    async fn access_for(
        &self,
        user_id: UserId,
        server: &Server,
    ) -> Result<ServerAccess, DomainError>;
}
