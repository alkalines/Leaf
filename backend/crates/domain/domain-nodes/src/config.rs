//! Node configuration, credentials, and enrollment.
//!
//! The panel pushes a node's connection settings to its agent as a
//! [`NodeConfig`]. Daemon overrides stay in the agent's own configuration and
//! are never copied into the node record or the pushed document.

use async_trait::async_trait;
use jiff::Timestamp;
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

/// A certificate the CA issued for a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedNodeCertificate {
    /// The signed certificate, PEM encoded.
    pub certificate_pem: String,
    /// The certificate serial number, uppercase hex.
    pub serial: String,
    /// The SHA-256 fingerprint of the certificate's DER encoding, lowercase hex.
    pub fingerprint_sha256: String,
    /// When the certificate becomes valid.
    pub not_before: Timestamp,
    /// When the certificate expires.
    pub not_after: Timestamp,
}

/// Signs and tracks node certificates, revocation, and signed PQ public keys.
#[async_trait]
pub trait NodeCertificateAuthority: Send + Sync {
    /// Sign `csr_pem` for `node_name` with a bounded lifetime.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the CSR, identity, or lifetime
    /// is invalid, and the adapter's own failure when the CA is unavailable.
    async fn sign_node_csr(
        &self,
        node_name: &str,
        csr_pem: &str,
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<IssuedNodeCertificate, DomainError>;

    /// Record `fingerprint_sha256` as revoked.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the fingerprint is blank and
    /// the adapter's own failure when the revocation list cannot be written.
    async fn revoke_certificate(&self, fingerprint_sha256: &str) -> Result<(), DomainError>;

    /// Whether `fingerprint_sha256` has been revoked.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure when the revocation list cannot be
    /// read.
    async fn is_revoked(&self, fingerprint_sha256: &str) -> Result<bool, DomainError>;

    /// Sign a node's static PQ public key as an X.509 object bound to `node_id`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key or lifetime is invalid
    /// and the adapter's own failure when the object cannot be signed.
    async fn sign_pq_public_key(
        &self,
        node_id: &str,
        pq_public_key: &[u8],
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<String, DomainError>;

    /// Verify a signed PQ public key object and return the embedded raw key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the object does not verify,
    /// names another node, has expired, or has been revoked.
    async fn verify_pq_public_key(
        &self,
        object_pem: &str,
        expected_node_id: &str,
        now: Timestamp,
    ) -> Result<Vec<u8>, DomainError>;

    /// The SHA-256 fingerprint of a PEM certificate, lowercase hex.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the PEM is not a certificate.
    async fn certificate_fingerprint(&self, certificate_pem: &str) -> Result<String, DomainError>;

    /// The CA certificate, PEM encoded, which nodes trust.
    fn ca_pem(&self) -> String;
}

/// A node's verified static post-quantum public key bytes.
///
/// The panel obtains the bytes by verifying the node's CA-signed PQ key object
/// before opening an envelope to the node; the node never uses a shared secret
/// in place of this key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodePqPublicKey(Vec<u8>);

impl NodePqPublicKey {
    /// Build a verified key from its raw bytes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key is empty.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, DomainError> {
        if bytes.is_empty() {
            return Err(DomainError::validation(
                "pq_public_key",
                "must not be empty",
            ));
        }
        Ok(Self(bytes))
    }

    /// The raw key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}
