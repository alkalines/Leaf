//! What the panel returns to a client opening an SFTP session.

use jiff::Timestamp;
use leaf_kernel::id::NodeId;

use crate::account::SftpLoginName;
use crate::endpoint::SftpEndpoint;

/// The node endpoint, login name, and single-use capability a client needs to
/// connect to a server's SFTP endpoint directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpSessionGrant {
    node_id: NodeId,
    endpoint: SftpEndpoint,
    username: SftpLoginName,
    capability_token: String,
    capability_id: String,
    expires_at: Timestamp,
}

impl SftpSessionGrant {
    pub(crate) fn new(
        node_id: NodeId,
        endpoint: SftpEndpoint,
        username: SftpLoginName,
        capability_token: String,
        capability_id: String,
        expires_at: Timestamp,
    ) -> Self {
        Self {
            node_id,
            endpoint,
            username,
            capability_token,
            capability_id,
            expires_at,
        }
    }

    /// The node hosting the server.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The node's SFTP endpoint the client dials.
    #[must_use]
    pub fn endpoint(&self) -> &SftpEndpoint {
        &self.endpoint
    }

    /// The SFTP login name the client presents to the node.
    #[must_use]
    pub fn username(&self) -> &SftpLoginName {
        &self.username
    }

    /// The panel-signed single-use capability the client presents as the SFTP
    /// password.
    #[must_use]
    pub fn capability_token(&self) -> &str {
        &self.capability_token
    }

    /// The capability's unique identifier, for logs and the audit trail.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// When the capability stops being accepted.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }
}
