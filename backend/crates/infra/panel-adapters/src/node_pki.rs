//! The panel's node certificate authority adapter.

use async_trait::async_trait;
use domain_nodes::{IssuedNodeCertificate, NodeCertificateAuthority};
use jiff::Timestamp;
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
    async fn sign_node_csr(
        &self,
        node_name: &str,
        csr_pem: &str,
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<IssuedNodeCertificate, DomainError> {
        let issued = self
            .authority
            .sign_node_csr(node_name, csr_pem, now, ttl_seconds)
            .map_err(|error| map_error(&error))?;

        Ok(IssuedNodeCertificate {
            certificate_pem: issued.certificate_pem,
            serial: issued.serial,
            fingerprint_sha256: issued.fingerprint_sha256,
            not_before: issued.not_before,
            not_after: issued.not_after,
        })
    }

    async fn revoke_certificate(&self, fingerprint_sha256: &str) -> Result<(), DomainError> {
        self.authority
            .revoke_certificate(fingerprint_sha256)
            .map_err(|error| map_error(&error))
    }

    async fn is_revoked(&self, fingerprint_sha256: &str) -> Result<bool, DomainError> {
        Ok(self.authority.is_revoked(fingerprint_sha256))
    }

    async fn sign_pq_public_key(
        &self,
        node_id: &str,
        pq_public_key: &[u8],
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<String, DomainError> {
        self.authority
            .sign_pq_public_key(node_id, pq_public_key, now, ttl_seconds)
            .map_err(|error| map_error(&error))
    }

    async fn verify_pq_public_key(
        &self,
        object_pem: &str,
        expected_node_id: &str,
        now: Timestamp,
    ) -> Result<Vec<u8>, DomainError> {
        self.authority
            .verify_pq_public_key(object_pem, expected_node_id, now)
            .map_err(|error| map_error(&error))
    }

    async fn certificate_fingerprint(&self, certificate_pem: &str) -> Result<String, DomainError> {
        pki::certificate_fingerprint(certificate_pem).map_err(|error| map_error(&error))
    }

    fn ca_pem(&self) -> String {
        self.authority.ca_pem().to_owned()
    }
}

fn map_error(error: &PkiError) -> DomainError {
    match error {
        PkiError::Io { .. } | PkiError::Locked | PkiError::GrantKey(_) => {
            DomainError::unavailable(error.to_string())
        }
        PkiError::Rcgen(_)
        | PkiError::Parse { .. }
        | PkiError::Lifetime(_)
        | PkiError::NodeIdentity(_)
        | PkiError::PublicKey(_)
        | PkiError::Verification(_)
        | PkiError::UnknownNode(_) => DomainError::validation("certificate", error.to_string()),
    }
}
