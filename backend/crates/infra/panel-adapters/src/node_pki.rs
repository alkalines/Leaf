//! The panel's node certificate authority adapter.

use async_trait::async_trait;
use domain_nodes::{NodeCertificateAuthority, PanelIdentityPort};
use leaf_kernel::error::DomainError;
use pki::{CertificateAuthority, PanelIdentity, PkiError};

/// The panel's hybrid identity behind the node service port.
pub struct PanelIdentityKeys {
    identity: PanelIdentity,
}

impl PanelIdentityKeys {
    /// Wrap an already loaded panel identity.
    #[must_use]
    pub fn new(identity: PanelIdentity) -> Self {
        Self { identity }
    }
}

impl PanelIdentityPort for PanelIdentityKeys {
    fn public(&self) -> pq_envelope::IdentityPublic {
        self.identity.public()
    }

    fn sign_node_binding(
        &self,
        node_id: &str,
        identity: &pq_envelope::IdentityPublic,
        issued_at_ms: i64,
    ) -> Result<pq_envelope::NodeBinding, DomainError> {
        self.identity
            .sign_node_binding(node_id, identity, issued_at_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }

    fn open_bootstrap(
        &self,
        purpose: &str,
        sealed: &pq_envelope::SealedBootstrap,
    ) -> Result<Vec<u8>, DomainError> {
        pq_envelope::open_bootstrap(self.identity.keypair().kem(), purpose, sealed)
            .map_err(|error| DomainError::validation("enrollment", error.to_string()))
    }
}

/// Signs node certificate requests with the panel's CA.
pub struct NodePki {
    authority: CertificateAuthority,
}

impl NodePki {
    /// Wrap an already loaded CA.
    #[must_use]
    pub fn new(authority: CertificateAuthority) -> Self {
        Self { authority }
    }
}

#[async_trait]
impl NodeCertificateAuthority for NodePki {
    async fn sign_node_csr(&self, node_name: &str, csr_pem: &str) -> Result<String, DomainError> {
        self.authority
            .sign_node_csr(node_name, csr_pem)
            .map_err(|error| match error {
                PkiError::Io { .. }
                | PkiError::AlreadyExists { .. }
                | PkiError::MissingIdentity { .. }
                | PkiError::InsecurePermissions { .. }
                | PkiError::Identity(_) => DomainError::unavailable(error.to_string()),
                PkiError::Rcgen(_) | PkiError::Parse { .. } => {
                    DomainError::validation("csr_pem", error.to_string())
                }
            })
    }

    fn ca_pem(&self) -> String {
        self.authority.ca_pem().to_owned()
    }
}
