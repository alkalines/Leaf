use std::fs;
use std::path::Path;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls_pemfile::{certs, private_key};

use crate::TransportError;

/// PEM-encoded certificate chain and private key plus the CA certificates that
/// authenticate the peer.
///
/// The profile is mutual: the server uses the CA bundle to verify client
/// certificates and the client uses it to verify the server certificate.
pub struct TlsMaterial {
    ca_certs: Vec<CertificateDer<'static>>,
    cert_chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}

impl TlsMaterial {
    /// Load `ca.pem`, `{name}.pem`, and `{name}-key.pem` from `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::Read`] when a file is missing or unreadable,
    /// and [`TransportError::Material`] when a PEM document lacks a certificate
    /// or private key. There is no plaintext fallback.
    pub fn load(dir: &Path, name: &str) -> Result<Self, TransportError> {
        let ca_pem = read_file(&dir.join("ca.pem"))?;
        let cert_pem = read_file(&dir.join(format!("{name}.pem")))?;
        let key_pem = read_file(&dir.join(format!("{name}-key.pem")))?;
        Self::from_pem(&ca_pem, &cert_pem, &key_pem)
    }

    /// Build material from PEM documents: the CA bundle, the certificate
    /// chain, and the private key.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::Material`] when a document has no certificate
    /// or no private key, or contains an unreadable item.
    pub fn from_pem(ca_pem: &str, cert_pem: &str, key_pem: &str) -> Result<Self, TransportError> {
        let ca_certs = parse_certs("CA bundle", ca_pem)?;
        let cert_chain = parse_certs("certificate chain", cert_pem)?;
        let key = parse_key(key_pem)?;
        Ok(Self {
            ca_certs,
            cert_chain,
            key,
        })
    }

    pub(crate) fn ca_certs(&self) -> &[CertificateDer<'static>] {
        &self.ca_certs
    }

    pub(crate) fn cert_chain(&self) -> Vec<CertificateDer<'static>> {
        self.cert_chain.clone()
    }

    pub(crate) fn key(&self) -> PrivateKeyDer<'static> {
        self.key.clone_key()
    }
}

fn read_file(path: &Path) -> Result<String, TransportError> {
    fs::read_to_string(path).map_err(|source| TransportError::Read {
        path: path.to_path_buf(),
        source,
    })
}

fn parse_certs(
    part: &'static str,
    pem: &str,
) -> Result<Vec<CertificateDer<'static>>, TransportError> {
    let mut reader = pem.as_bytes();
    let certs = certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| TransportError::Material {
            part,
            reason: error.to_string(),
        })?;
    if certs.is_empty() {
        return Err(TransportError::Material {
            part,
            reason: "no certificate found".to_owned(),
        });
    }
    Ok(certs)
}

fn parse_key(pem: &str) -> Result<PrivateKeyDer<'static>, TransportError> {
    let mut reader = pem.as_bytes();
    private_key(&mut reader)
        .map_err(|error| TransportError::Material {
            part: "private key",
            reason: error.to_string(),
        })?
        .ok_or(TransportError::Material {
            part: "private key",
            reason: "no private key found".to_owned(),
        })
}
