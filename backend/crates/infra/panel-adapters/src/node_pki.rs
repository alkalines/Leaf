//! The panel's node certificate authority adapter.

use async_trait::async_trait;
use domain_nodes::NodeCertificateAuthority;
use leaf_kernel::error::DomainError;
use pki::{CertificateAuthority, PkiError};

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
                PkiError::Io { .. } => DomainError::unavailable(error.to_string()),
                PkiError::Rcgen(_) | PkiError::Parse { .. } => {
                    DomainError::validation("csr_pem", error.to_string())
                }
            })
    }

    fn ca_pem(&self) -> String {
        self.authority.ca_pem().to_owned()
    }
}
