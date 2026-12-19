//! Node configuration, credentials, and enrollment.
//!
//! The panel pushes a node's connection settings to its agent as a
//! [`NodeConfig`]. Daemon overrides stay in the agent's own configuration and
//! are never copied into the node record or the pushed document.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::node::Node;
use crate::scheme::NodeScheme;

/// The scope a node credential carries: reading its configuration.
pub const NODE_READ_SCOPE: &str = "node-read";

/// The prefix that marks a node credential and binds it to the node-read scope.
pub const NODE_CREDENTIAL_PREFIX: &str = "leafnode_read_";

/// The prefix that marks a one-time enrollment token.
pub const ENROLLMENT_TOKEN_PREFIX: &str = "leafenroll_";

/// How long a node credential stays valid (24 hours).
pub const NODE_CREDENTIAL_TTL_SECONDS: i64 = 24 * 60 * 60;

/// How long a one-time enrollment token stays valid (one hour).
pub const ENROLLMENT_TOKEN_TTL_SECONDS: i64 = 60 * 60;

/// What a configuration document shows where a caller may not read a secret.
pub const REDACTED_VALUE: &str = "[redacted]";

/// The node configuration the panel pushes to its agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfig {
    /// The node the configuration belongs to.
    pub node_id: NodeId,
    /// The operator-facing name.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Scheme the daemon API uses.
    pub scheme: NodeScheme,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: bool,
    /// Port the daemon listens on.
    pub daemon_listen_port: u16,
    /// Port clients reach the daemon on.
    pub daemon_connect_port: u16,
    /// Port the SFTP service listens on.
    pub daemon_sftp_port: u16,
    /// Optional hostname advertised for SFTP.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes.
    pub base_directory: String,
    /// Upload size limit in bytes; zero uses the node default.
    pub upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    pub public: bool,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
}

impl NodeConfig {
    /// Build the pushed configuration from a node's fields.
    #[must_use]
    pub fn from_node(node: &Node) -> Self {
        Self {
            node_id: node.id(),
            name: node.name().to_owned(),
            hostname: node.hostname().to_owned(),
            port: node.port(),
            scheme: node.scheme(),
            behind_proxy: node.is_behind_proxy(),
            daemon_listen_port: node.daemon_listen_port(),
            daemon_connect_port: node.daemon_connect_port(),
            daemon_sftp_port: node.daemon_sftp_port(),
            sftp_alias: node.sftp_alias().map(str::to_owned),
            base_directory: node.base_directory().to_owned(),
            upload_size_bytes: node.upload_size_bytes(),
            public: node.is_public(),
            description: node.description().map(str::to_owned),
            tags: node.tags().iter().cloned().collect(),
        }
    }
}

/// A verified node credential and the scope it grants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCredentialGrant {
    node_id: NodeId,
    scope: String,
}

impl NodeCredentialGrant {
    /// Build a grant for one node.
    #[must_use]
    pub fn new(node_id: NodeId, scope: impl Into<String>) -> Self {
        Self {
            node_id,
            scope: scope.into(),
        }
    }

    /// The node the credential belongs to.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The scope the credential grants.
    #[must_use]
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Whether the grant carries `scope`.
    #[must_use]
    pub fn allows(&self, scope: &str) -> bool {
        self.scope == scope
    }
}

/// Signs a node's certificate signing request with the panel's CA.
#[async_trait]
pub trait NodeCertificateAuthority: Send + Sync {
    /// Sign `csr_pem` for `node_name`, returning the certificate PEM.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the CSR cannot be parsed or
    /// signed, and the adapter's own failure when the CA is unavailable.
    async fn sign_node_csr(&self, node_name: &str, csr_pem: &str) -> Result<String, DomainError>;

    /// The CA certificate, PEM encoded, which nodes trust.
    fn ca_pem(&self) -> String;
}
