//! `CertificateAuthority` built on rcgen: issues node and panel client certificates.
//!
//! One CA per deployment, its key in `PKI_DIR`. The panel connects to every node
//! with a client certificate from this CA, and each node serves a certificate
//! from it, so mTLS is mutual: the node rejects a client without one and the
//! panel rejects a node it did not issue.
//!
//! Nodes generate their own private keys and obtain a short-lived certificate by
//! sending a CSR; the private key never leaves the node. The CA also signs the
//! node's static post-quantum public key as an X.509 object bound to the node
//! id, and keeps the revocation list that the panel checks before trusting a
//! presented certificate.

pub mod grants;
pub mod pq_key;

pub use grants::{
    GRANT_SIGNING_KEY_FILE, GRANT_VERIFYING_KEY_FILE, GrantSigningKey, load_grant_public_key,
};
pub use pq_key::NodePqKey;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jiff::Timestamp;
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, CustomExtension,
    DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    PKCS_ECDSA_P256_SHA256, SanType, SerialNumber,
};
use sha2::{Digest, Sha256};
use thiserror::Error;
use x509_parser::extensions::GeneralName;
use x509_parser::pem::{Pem, parse_x509_pem};
use x509_parser::prelude::{FromDer, X509Certificate};

/// Default lifetime of an issued node certificate (24 hours).
pub const NODE_CERTIFICATE_TTL_SECONDS: i64 = 24 * 60 * 60;

/// The longest lifetime the CA will sign (30 days).
pub const MAX_CERTIFICATE_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// The size in bytes of a raw ML-KEM-768 public key.
pub const PQ_PUBLIC_KEY_LEN: usize = 1184;

/// The OID of the custom extension carrying a node's PQ public key.
pub const PQ_PUBLIC_KEY_OID: &[u64] = &[1, 3, 6, 1, 4, 1, 32473, 1, 1];

/// The file in the PKI directory holding revoked certificate fingerprints.
const REVOCATION_FILE: &str = "revoked.txt";

/// What can go wrong while issuing certificates.
#[derive(Debug, Error)]
pub enum PkiError {
    /// A file in `PKI_DIR` could not be read or written.
    #[error("reading or writing {path}: {source}")]
    Io {
        /// The file involved.
        path: PathBuf,
        /// The underlying error.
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

    /// A certificate lifetime is not positive or exceeds the CA maximum.
    #[error("invalid certificate lifetime: {0}")]
    Lifetime(String),

    /// A node identity is blank or not a valid certificate name.
    #[error("invalid node identity: {0}")]
    NodeIdentity(String),

    /// A post-quantum public key has the wrong shape.
    #[error("invalid post-quantum public key: {0}")]
    PublicKey(String),

    /// A certificate or signed object failed verification.
    #[error("verifying certificate: {0}")]
    Verification(String),

    /// No certificate has been issued for the node by this CA instance.
    #[error("no certificate is recorded for node {0}")]
    UnknownNode(String),

    /// The CA's in-memory state was poisoned by an earlier panic.
    #[error("the certificate authority state is unavailable")]
    Locked,

    /// Grant signing or verification key material is missing or malformed.
    #[error("grant key material: {0}")]
    GrantKey(String),
}

/// The material written for one issued certificate.
#[derive(Debug, Clone)]
pub struct Issued {
    /// The certificate, PEM encoded.
    pub cert_path: PathBuf,
    /// Its private key, PEM encoded.
    pub key_path: PathBuf,
}

/// A certificate the CA issued for a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedCertificate {
    /// The certificate, PEM encoded.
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

/// A node's locally generated private key and the CSR built from it.
///
/// The private key is written only to `{dir}/{node_id}-key.pem` with owner-only
/// permissions; it is never included in the CSR or the certificate request.
pub struct NodeKey {
    node_id: String,
    key_path: PathBuf,
    csr_path: PathBuf,
    csr_pem: String,
}

impl fmt::Debug for NodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeKey")
            .field("node_id", &self.node_id)
            .field("key_path", &self.key_path)
            .field("csr_path", &self.csr_path)
            .finish_non_exhaustive()
    }
}

impl NodeKey {
    /// Generate a fresh ECDSA P-256 key pair for `node_id` inside `dir`.
    ///
    /// Writes the private key to `{dir}/{node_id}-key.pem` with mode `0600` and
    /// the certificate signing request to `{dir}/{node_id}.csr.pem`, both
    /// atomically.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the identity is blank, the key cannot be
    /// generated, or the files cannot be written.
    pub fn generate(dir: impl AsRef<Path>, node_id: &str) -> Result<Self, PkiError> {
        let dir = dir.as_ref();
        validate_node_identity(node_id)?;
        std::fs::create_dir_all(dir).map_err(|source| PkiError::Io {
            path: dir.to_path_buf(),
            source,
        })?;

        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let key_pem = key.serialize_pem();

        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, node_id);
        params.subject_alt_names = vec![SanType::DnsName(node_id.try_into()?)];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        let csr_pem = params.serialize_request(&key)?.pem()?;

        let key_path = dir.join(format!("{node_id}-key.pem"));
        let csr_path = dir.join(format!("{node_id}.csr.pem"));
        write_atomic(&key_path, key_pem.as_bytes(), 0o600)?;
        write_atomic(&csr_path, csr_pem.as_bytes(), 0o644)?;

        Ok(Self {
            node_id: node_id.to_owned(),
            key_path,
            csr_path,
            csr_pem,
        })
    }

    /// The node identity the key and CSR belong to.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Where the private key was written.
    #[must_use]
    pub fn key_path(&self) -> &Path {
        &self.key_path
    }

    /// Where the certificate signing request was written.
    #[must_use]
    pub fn csr_path(&self) -> &Path {
        &self.csr_path
    }

    /// The certificate signing request, PEM encoded.
    #[must_use]
    pub fn csr_pem(&self) -> &str {
        &self.csr_pem
    }
}

/// The deployment's certificate authority.
#[derive(Debug)]
pub struct CertificateAuthority {
    dir: PathBuf,
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
    revoked: Mutex<BTreeSet<String>>,
    issued: Mutex<BTreeMap<String, String>>,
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

        write_atomic(&dir.join("ca.pem"), ca_pem.as_bytes(), 0o644)?;
        write_atomic(&dir.join("ca-key.pem"), key_pem.as_bytes(), 0o600)?;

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

        let revoked = load_revocations(&dir)?;

        Ok(Self {
            dir,
            ca_pem,
            issuer,
            revoked: Mutex::new(revoked),
            issued: Mutex::new(BTreeMap::new()),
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

    /// Sign a node's certificate signing request for a bounded lifetime.
    ///
    /// The CSR's requested subject and extensions are replaced with the node's
    /// name and server-auth usage, so a request cannot obtain another identity
    /// or a client certificate. The CSR's public key is kept, so the private key
    /// stays on the node.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the lifetime is out of bounds, the node
    /// identity is invalid, the CSR cannot be parsed or verified, or the
    /// certificate cannot be signed.
    pub fn sign_node_csr(
        &self,
        node: &str,
        csr_pem: &str,
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<IssuedCertificate, PkiError> {
        validate_node_identity(node)?;
        let (not_before, not_after) = validity(now, ttl_seconds)?;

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
        csr.params.custom_extensions = Vec::new();
        csr.params.not_before = to_offset(not_before)?;
        csr.params.not_after = to_offset(not_after)?;
        let serial = random_serial();
        csr.params.serial_number = Some(SerialNumber::from_slice(&serial));

        let cert = csr.signed_by(&self.issuer)?;
        let certificate_pem = cert.pem();
        let fingerprint_sha256 = fingerprint_der(cert.der());

        if let Ok(mut issued) = self.issued.lock() {
            issued.insert(node.to_owned(), fingerprint_sha256.clone());
        }

        Ok(IssuedCertificate {
            certificate_pem,
            serial: hex::encode_upper(&serial),
            fingerprint_sha256,
            not_before,
            not_after,
        })
    }

    /// Record `fingerprint_sha256` as revoked and persist the list.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the fingerprint is blank, the state is locked,
    /// or the revocation list cannot be written.
    pub fn revoke_certificate(&self, fingerprint_sha256: &str) -> Result<(), PkiError> {
        let fingerprint = fingerprint_sha256.trim().to_ascii_lowercase();
        if fingerprint.is_empty() {
            return Err(PkiError::Verification(
                "blank certificate fingerprint".to_owned(),
            ));
        }

        let Ok(mut revoked) = self.revoked.lock() else {
            return Err(PkiError::Locked);
        };
        if revoked.contains(&fingerprint) {
            return Ok(());
        }

        let mut updated = revoked.clone();
        updated.insert(fingerprint);
        let mut contents = String::new();
        for entry in &updated {
            contents.push_str(entry);
            contents.push('\n');
        }
        write_atomic(&self.dir.join(REVOCATION_FILE), contents.as_bytes(), 0o644)?;
        *revoked = updated;

        Ok(())
    }

    /// Whether `fingerprint_sha256` has been revoked.
    #[must_use]
    pub fn is_revoked(&self, fingerprint_sha256: &str) -> bool {
        let fingerprint = fingerprint_sha256.trim().to_ascii_lowercase();
        match self.revoked.lock() {
            Ok(revoked) => revoked.contains(&fingerprint),
            Err(_) => true,
        }
    }

    /// Revoke the most recently issued certificate for `node_id`.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::UnknownNode`] when this CA instance has not issued a
    /// certificate for the node, and propagates revocation failures.
    pub fn revoke_node_certificate(&self, node_id: &str) -> Result<(), PkiError> {
        let fingerprint = {
            let issued = self.issued.lock().map_err(|_| PkiError::Locked)?;
            issued
                .get(node_id)
                .cloned()
                .ok_or_else(|| PkiError::UnknownNode(node_id.to_owned()))?
        };

        self.revoke_certificate(&fingerprint)
    }

    /// Sign a node's static post-quantum public key as an X.509 object.
    ///
    /// The object names `node_id` in its subject and SAN, is not a CA, and
    /// carries the public key as a critical custom extension holding the DER
    /// OCTET STRING of the raw key.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the lifetime is out of bounds, the node
    /// identity is invalid, the key is not [`PQ_PUBLIC_KEY_LEN`] bytes, or the
    /// object cannot be signed.
    pub fn sign_pq_public_key(
        &self,
        node_id: &str,
        pq_public_key: &[u8],
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<String, PkiError> {
        validate_node_identity(node_id)?;
        if pq_public_key.len() != PQ_PUBLIC_KEY_LEN {
            return Err(PkiError::PublicKey(format!(
                "expected {PQ_PUBLIC_KEY_LEN} bytes, got {}",
                pq_public_key.len()
            )));
        }
        let (not_before, not_after) = validity(now, ttl_seconds)?;

        // The object binds a public key, not a key pair: the subject key is an
        // ephemeral P-256 key that is discarded as soon as the object is signed.
        let subject = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let mut params = CertificateParams::default();
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, node_id);
        params.distinguished_name = name;
        params.subject_alt_names = vec![SanType::DnsName(node_id.try_into()?)];
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.not_before = to_offset(not_before)?;
        params.not_after = to_offset(not_after)?;
        let serial = random_serial();
        params.serial_number = Some(SerialNumber::from_slice(&serial));
        let mut extension =
            CustomExtension::from_oid_content(PQ_PUBLIC_KEY_OID, der_octet_string(pq_public_key));
        extension.set_criticality(true);
        params.custom_extensions = vec![extension];

        let cert = params.signed_by(&subject, &self.issuer)?;
        Ok(cert.pem())
    }

    /// Verify a signed PQ public key object against this CA and revocation list.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the object does not verify, names another
    /// node, has expired, or has been revoked.
    pub fn verify_pq_public_key(
        &self,
        object_pem: &str,
        expected_node_id: &str,
        now: Timestamp,
    ) -> Result<Vec<u8>, PkiError> {
        let key = verify_pq_public_key(object_pem, &self.ca_pem, expected_node_id, now)?;
        let fingerprint = certificate_fingerprint(object_pem)?;
        if self.is_revoked(&fingerprint) {
            return Err(PkiError::Verification(
                "the object has been revoked".to_owned(),
            ));
        }

        Ok(key)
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
        write_atomic(&cert_path, cert.pem().as_bytes(), 0o644)?;
        write_atomic(&key_path, key.serialize_pem().as_bytes(), 0o600)?;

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

/// Verify a CA-signed PQ public key object and return the embedded raw key.
///
/// Checks the signature against `ca_pem`, the node binding in the subject and
/// SAN, the validity window around `now`, and the critical custom extension.
///
/// # Errors
///
/// Returns [`PkiError`] when any check fails or the object is malformed.
pub fn verify_pq_public_key(
    pem: &str,
    ca_pem: &str,
    expected_node_id: &str,
    now: Timestamp,
) -> Result<Vec<u8>, PkiError> {
    let object = parse_pem(pem)?;
    let ca = parse_pem(ca_pem)?;
    let (_, ca_cert) = X509Certificate::from_der(&ca.contents)
        .map_err(|error| PkiError::Verification(format!("CA certificate: {error}")))?;
    let (_, cert) = X509Certificate::from_der(&object.contents)
        .map_err(|error| PkiError::Verification(format!("certificate: {error}")))?;

    cert.verify_signature(Some(ca_cert.public_key()))
        .map_err(|error| PkiError::Verification(format!("signature: {error}")))?;

    let now_seconds = now.as_second();
    if now_seconds < cert.validity().not_before.timestamp() {
        return Err(PkiError::Verification(
            "the object is not yet valid".to_owned(),
        ));
    }
    if now_seconds > cert.validity().not_after.timestamp() {
        return Err(PkiError::Verification("the object has expired".to_owned()));
    }

    let common_name = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|attribute| attribute.as_str().ok());
    if common_name != Some(expected_node_id) {
        return Err(PkiError::Verification(
            "the object names another node".to_owned(),
        ));
    }
    let san_names_node =
        cert.subject_alternative_name()
            .map_err(|error| PkiError::Verification(format!("subject alternative name: {error}")))?
            .is_some_and(|extension| {
                extension.value.general_names.iter().any(
                    |name| matches!(name, GeneralName::DNSName(dns) if *dns == expected_node_id),
                )
            });
    if !san_names_node {
        return Err(PkiError::Verification(
            "the object's subject alternative name names another node".to_owned(),
        ));
    }

    let extension = cert
        .extensions()
        .iter()
        .find(|extension| {
            extension
                .oid
                .iter()
                .is_some_and(|components| components.eq(PQ_PUBLIC_KEY_OID.iter().copied()))
        })
        .ok_or_else(|| PkiError::Verification("missing PQ public key extension".to_owned()))?;
    if !extension.critical {
        return Err(PkiError::Verification(
            "the PQ public key extension must be critical".to_owned(),
        ));
    }

    parse_der_octet_string(extension.value)
}

/// The SHA-256 fingerprint of a PEM certificate's DER encoding, lowercase hex.
///
/// # Errors
///
/// Returns [`PkiError`] when the PEM is not a certificate.
pub fn certificate_fingerprint(certificate_pem: &str) -> Result<String, PkiError> {
    let pem = parse_pem(certificate_pem)?;
    Ok(fingerprint_der(&pem.contents))
}

/// Validate a certificate lifetime and return its validity window.
fn validity(now: Timestamp, ttl_seconds: i64) -> Result<(Timestamp, Timestamp), PkiError> {
    if ttl_seconds <= 0 {
        return Err(PkiError::Lifetime("must be positive".to_owned()));
    }
    if ttl_seconds > MAX_CERTIFICATE_TTL_SECONDS {
        return Err(PkiError::Lifetime(format!(
            "must not exceed {MAX_CERTIFICATE_TTL_SECONDS} seconds"
        )));
    }
    let not_after = Timestamp::from_second(now.as_second() + ttl_seconds)
        .map_err(|error| PkiError::Lifetime(error.to_string()))?;

    Ok((now, not_after))
}

fn validate_node_identity(node_id: &str) -> Result<(), PkiError> {
    if node_id.trim().is_empty() {
        return Err(PkiError::NodeIdentity("blank".to_owned()));
    }

    Ok(())
}

fn to_offset(instant: Timestamp) -> Result<time::OffsetDateTime, PkiError> {
    time::OffsetDateTime::from_unix_timestamp(instant.as_second())
        .map_err(|error| PkiError::Lifetime(error.to_string()))
}

fn random_serial() -> Vec<u8> {
    let mut serial: [u8; 16] = rand::random();
    serial[0] = (serial[0] & 0x7f) | 0x01;
    serial.to_vec()
}

fn fingerprint_der(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

fn parse_pem(pem: &str) -> Result<Pem, PkiError> {
    let (_, parsed) = parse_x509_pem(pem.as_bytes())
        .map_err(|_| PkiError::Verification("malformed PEM".to_owned()))?;
    if parsed.label != "CERTIFICATE" {
        return Err(PkiError::Verification(
            "the PEM block is not a certificate".to_owned(),
        ));
    }

    Ok(parsed)
}

/// Encode `bytes` as a DER OCTET STRING.
fn der_octet_string(bytes: &[u8]) -> Vec<u8> {
    let mut encoded = vec![0x04];
    let length = bytes.len();
    if length < 0x80 {
        encoded.push(u8::try_from(length).unwrap_or(0x80));
    } else {
        let bytes_of_length = length.to_be_bytes();
        let first_significant = bytes_of_length
            .iter()
            .position(|byte| *byte != 0)
            .unwrap_or(bytes_of_length.len() - 1);
        let significant = &bytes_of_length[first_significant..];
        encoded.push(0x80 | u8::try_from(significant.len()).unwrap_or(4));
        encoded.extend_from_slice(significant);
    }
    encoded.extend_from_slice(bytes);
    encoded
}

/// Decode a DER OCTET STRING that must consume `bytes` entirely.
fn parse_der_octet_string(bytes: &[u8]) -> Result<Vec<u8>, PkiError> {
    let invalid = |reason: &str| PkiError::Verification(reason.to_owned());

    let (&tag, rest) = bytes
        .split_first()
        .ok_or_else(|| invalid("empty PQ public key extension"))?;
    if tag != 0x04 {
        return Err(invalid(
            "the PQ public key extension is not an OCTET STRING",
        ));
    }
    let (&first, rest) = rest
        .split_first()
        .ok_or_else(|| invalid("truncated PQ public key extension"))?;
    let (length, data) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return Err(invalid("unsupported PQ public key extension length"));
        }
        let mut length = 0usize;
        for byte in &rest[..count] {
            length = (length << 8) | usize::from(*byte);
        }
        (length, &rest[count..])
    };
    if data.len() != length {
        return Err(invalid("the PQ public key extension length does not match"));
    }

    Ok(data.to_vec())
}

fn load_revocations(dir: &Path) -> Result<BTreeSet<String>, PkiError> {
    let path = dir.join(REVOCATION_FILE);
    if !path.exists() {
        return Ok(BTreeSet::new());
    }
    let contents = read(&path)?;

    Ok(contents
        .lines()
        .map(|line| line.trim().to_ascii_lowercase())
        .filter(|line| !line.is_empty())
        .collect())
}

/// Write `bytes` to `path` atomically with the given permission bits.
///
/// The data goes to a temporary file in the same directory, is flushed to disk,
/// renamed over `path`, and the directory is flushed so the rename survives a
/// crash.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), PkiError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| PkiError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the path has no file name",
            ),
        })?;
    let temp = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));

    let result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(mode);
        }
        #[cfg(not(unix))]
        let _ = mode;

        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)?;
        #[cfg(unix)]
        {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    })();

    if let Err(source) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(PkiError::Io {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}

fn read(path: &Path) -> Result<String, PkiError> {
    std::fs::read_to_string(path).map_err(|source| PkiError::Io {
        path: path.to_path_buf(),
        source,
    })
}
