//! `CertificateAuthority` built on rcgen: issues node and panel client certificates.
//!
//! One CA per deployment, its key in `PKI_DIR`. The panel connects to every node
//! with a client certificate from this CA, and each node serves a certificate
//! from it, so mTLS is mutual: the node rejects a client without one and the
//! panel rejects a node it did not issue.

use std::path::{Path, PathBuf};

use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DistinguishedName,
    DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use thiserror::Error;

/// What can go wrong while issuing certificates.
#[derive(Debug, Error)]
pub enum PkiError {
    /// A file in `PKI_DIR` could not be read or written.
    #[error("reading or writing {path}: {source}")]
    Io {
        /// The file involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },

    /// rcgen refused to build a certificate.
    #[error("generating a certificate: {0}")]
    Rcgen(#[from] rcgen::Error),

    /// A stored certificate or key could not be parsed.
    #[error("parsing {path}: {reason}")]
    Parse {
        /// The file involved.
        path: PathBuf,
        /// Why it failed.
        reason: String,
    },
}

/// The material written for one issued certificate.
#[derive(Debug, Clone)]
pub struct Issued {
    /// The certificate, PEM encoded.
    pub cert_path: PathBuf,
    /// Its private key, PEM encoded.
    pub key_path: PathBuf,
}

/// A freshly generated node key pair and its certificate signing request.
#[derive(Debug, Clone)]
pub struct GeneratedCsr {
    /// The certificate signing request, PEM encoded.
    pub csr_pem: String,
    /// The private key, PEM encoded.
    pub key_pem: String,
}

/// Generate a key pair and CSR for a node to enroll with the panel.
///
/// # Errors
///
/// Returns [`PkiError`] when the key pair or CSR cannot be built.
pub fn generate_csr(common_name: &str) -> Result<GeneratedCsr, PkiError> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, common_name);
    let csr = params.serialize_request(&key)?;
    Ok(GeneratedCsr {
        csr_pem: csr.pem()?,
        key_pem: key.serialize_pem(),
    })
}

/// The deployment's certificate authority.
#[derive(Debug)]
pub struct CertificateAuthority {
    dir: PathBuf,
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl CertificateAuthority {
    /// Create a CA in `dir`, writing `ca.pem` and `ca-key.pem`.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the directory cannot be created or the files
    /// written.
    pub fn init(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir).map_err(|source| PkiError::Io {
            path: dir.clone(),
            source,
        })?;

        let key = KeyPair::generate()?;
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "Leaf Panel CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];

        let ca_pem = params.self_signed(&key)?.pem();
        let key_pem = key.serialize_pem();

        write(&dir.join("ca.pem"), ca_pem.as_bytes())?;
        write(&dir.join("ca-key.pem"), key_pem.as_bytes())?;

        Self::from_material(dir, ca_pem, &key_pem)
    }

    /// Load the CA already present in `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when `ca.pem` or `ca-key.pem` is missing or invalid.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        let dir = dir.as_ref().to_path_buf();
        let ca_pem = read(&dir.join("ca.pem"))?;
        let key_pem = read(&dir.join("ca-key.pem"))?;

        Self::from_material(dir, ca_pem, &key_pem)
    }

    /// Load the CA in `dir`, creating it when absent.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when creating or reading the material fails.
    pub fn load_or_init(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        if dir.as_ref().join("ca.pem").exists() {
            Self::load(dir)
        } else {
            Self::init(dir)
        }
    }

    fn from_material(dir: PathBuf, ca_pem: String, key_pem: &str) -> Result<Self, PkiError> {
        let key_path = dir.join("ca-key.pem");
        let key = KeyPair::from_pem(key_pem).map_err(|error| PkiError::Parse {
            path: key_path,
            reason: error.to_string(),
        })?;

        let issuer = Issuer::from_ca_cert_pem(&ca_pem, key).map_err(|error| PkiError::Parse {
            path: dir.join("ca.pem"),
            reason: error.to_string(),
        })?;

        Ok(Self {
            dir,
            ca_pem,
            issuer,
        })
    }

    /// Issue a certificate for a node, under the given name.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the files cannot be written.
    pub fn issue_node_cert(&self, node: &str) -> Result<Issued, PkiError> {
        self.issue(node, ExtendedKeyUsagePurpose::ServerAuth)
    }

    /// Issue a certificate for a panel client, under the given name.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the files cannot be written.
    pub fn issue_panel_client_cert(&self, name: &str) -> Result<Issued, PkiError> {
        self.issue(name, ExtendedKeyUsagePurpose::ClientAuth)
    }

    /// Sign a node's certificate signing request under the given name.
    ///
    /// The node uses [`generate_csr`] to produce the request and keeps its
    /// private key local; the panel never sees the private key.
    ///
    /// The CSR's requested subject and extensions are replaced with the node's
    /// name and server-auth usage, so a request cannot obtain another identity
    /// or a client certificate.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the CSR cannot be parsed or verified, or the
    /// certificate cannot be signed.
    pub fn sign_node_csr(&self, node: &str, csr_pem: &str) -> Result<String, PkiError> {
        let mut csr = CertificateSigningRequestParams::from_pem(csr_pem)?;

        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, node);
        csr.params.distinguished_name = name;
        csr.params.subject_alt_names = vec![SanType::DnsName(node.try_into()?)];
        csr.params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        csr.params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        csr.params.is_ca = IsCa::NoCa;

        let cert = csr.signed_by(&self.issuer)?;
        Ok(cert.pem())
    }

    fn issue(&self, name: &str, usage: ExtendedKeyUsagePurpose) -> Result<Issued, PkiError> {
        let key = KeyPair::generate()?;

        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![usage];
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.subject_alt_names = vec![SanType::DnsName(name.try_into()?)];

        let cert = params.signed_by(&key, &self.issuer)?;

        let cert_path = self.dir.join(format!("{name}.pem"));
        let key_path = self.dir.join(format!("{name}-key.pem"));
        write(&cert_path, cert.pem().as_bytes())?;
        write(&key_path, key.serialize_pem().as_bytes())?;

        Ok(Issued {
            cert_path,
            key_path,
        })
    }

    /// The CA certificate, PEM encoded, which clients verify servers against.
    #[must_use]
    pub fn ca_pem(&self) -> &str {
        &self.ca_pem
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), PkiError> {
    std::fs::write(path, bytes).map_err(|source| PkiError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn read(path: &Path) -> Result<String, PkiError> {
    std::fs::read_to_string(path).map_err(|source| PkiError::Io {
        path: path.to_path_buf(),
        source,
    })
}
