//! Node key generation, short-lived certificates, revocation, and PQ key objects.

use std::os::unix::fs::PermissionsExt;

use base64::Engine;
use jiff::{SignedDuration, Timestamp};
use pki::{
    CertificateAuthority, MAX_CERTIFICATE_TTL_SECONDS, NODE_CERTIFICATE_TTL_SECONDS, NodeKey,
    PQ_PUBLIC_KEY_LEN, PkiError, certificate_fingerprint, verify_pq_public_key,
};
use tempfile::TempDir;
use x509_parser::extensions::GeneralName;
use x509_parser::pem::parse_x509_pem;
use x509_parser::prelude::FromDer;

fn dir() -> TempDir {
    TempDir::new().expect("a temporary directory")
}

fn now() -> Timestamp {
    "2026-12-21T10:00:00Z".parse().expect("a valid instant")
}

fn pq_key(fill: u8) -> Vec<u8> {
    vec![fill; PQ_PUBLIC_KEY_LEN]
}

fn file_mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path)
        .expect("the file metadata")
        .permissions()
        .mode()
        & 0o777
}

/// Rewrite the certificate with one byte of the embedded PQ key flipped.
fn tamper_extension(object_pem: &str, key: &[u8]) -> String {
    let (_, pem) = parse_x509_pem(object_pem.as_bytes()).expect("a PEM certificate");
    let mut der = pem.contents;
    let position = der
        .windows(key.len())
        .position(|window| window == key)
        .expect("the embedded PQ public key");
    der[position] ^= 0xff;

    let encoded = base64::engine::general_purpose::STANDARD.encode(&der);
    let mut tampered = String::from("-----BEGIN CERTIFICATE-----\n");
    for chunk in encoded.as_bytes().chunks(64) {
        tampered.push_str(std::str::from_utf8(chunk).expect("base64 is ascii"));
        tampered.push('\n');
    }
    tampered.push_str("-----END CERTIFICATE-----\n");
    tampered
}

#[test]
fn a_node_key_is_generated_locally_with_owner_only_permissions_and_a_csr() {
    let dir = dir();
    let key = NodeKey::generate(dir.path(), "node-1").expect("a node key");
    let key_path = dir.path().join("node-1-key.pem");
    let csr_path = dir.path().join("node-1.csr.pem");

    assert_eq!(key.key_path(), key_path);
    assert_eq!(key.csr_path(), csr_path);
    assert!(key_path.is_file());
    assert!(csr_path.is_file());
    assert_eq!(file_mode(&key_path), 0o600);
    assert!(
        key.csr_pem()
            .starts_with("-----BEGIN CERTIFICATE REQUEST-----")
    );
    let debug = format!("{key:?}");
    assert!(!debug.contains("PRIVATE KEY"), "{debug}");

    let ca = CertificateAuthority::init(dir.path().join("ca")).expect("a CA");
    let issued = ca
        .sign_node_csr("node-1", key.csr_pem(), now(), NODE_CERTIFICATE_TTL_SECONDS)
        .expect("signed");

    assert_eq!(issued.not_before, now());
    assert_eq!(
        issued.not_after,
        now() + SignedDuration::from_secs(NODE_CERTIFICATE_TTL_SECONDS)
    );
    assert_eq!(issued.serial.len(), 32);
    assert_eq!(
        issued.fingerprint_sha256,
        certificate_fingerprint(&issued.certificate_pem).expect("the fingerprint")
    );
    assert!(!issued.certificate_pem.contains("PRIVATE KEY"));
    let key_pem = std::fs::read_to_string(&key_path).expect("the key file");
    assert!(!issued.certificate_pem.contains(key_pem.trim()));

    let (_, pem) = parse_x509_pem(issued.certificate_pem.as_bytes()).expect("the PEM");
    let (_, cert) = x509_parser::certificate::X509Certificate::from_der(&pem.contents)
        .expect("the DER certificate");
    let common_name = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|attribute| attribute.as_str().ok());
    assert_eq!(common_name, Some("node-1"));
    assert_eq!(cert.validity().not_before.timestamp(), now().as_second());
    assert_eq!(
        cert.validity().not_after.timestamp(),
        issued.not_after.as_second()
    );
    let san = cert
        .subject_alternative_name()
        .expect("the SAN extension parses")
        .expect("a SAN extension");
    assert!(
        san.value
            .general_names
            .iter()
            .any(|name| matches!(name, GeneralName::DNSName("node-1"))),
        "the certificate must name the node"
    );
}

#[test]
fn the_ca_private_key_is_owner_only() {
    let dir = dir();
    CertificateAuthority::init(dir.path()).expect("a CA");

    assert_eq!(file_mode(&dir.path().join("ca-key.pem")), 0o600);
}

#[test]
fn certificate_lifetimes_are_bounded() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a CA");
    let key = NodeKey::generate(dir.path(), "node-1").expect("a node key");

    for ttl in [0, -1, MAX_CERTIFICATE_TTL_SECONDS + 1] {
        let error = ca
            .sign_node_csr("node-1", key.csr_pem(), now(), ttl)
            .expect_err("the lifetime is rejected");
        assert!(matches!(error, PkiError::Lifetime(_)), "{error}");
        assert!(
            ca.sign_pq_public_key("node-1", &pq_key(1), now(), ttl)
                .is_err(),
            "ttl {ttl} must be rejected for a PQ object too"
        );
    }
}

#[test]
fn revocation_is_recorded_and_survives_reload() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a CA");
    let key = NodeKey::generate(dir.path(), "node-1").expect("a node key");
    let issued = ca
        .sign_node_csr("node-1", key.csr_pem(), now(), NODE_CERTIFICATE_TTL_SECONDS)
        .expect("signed");

    assert!(!ca.is_revoked(&issued.fingerprint_sha256));
    ca.revoke_node_certificate("node-1").expect("revoked");
    assert!(ca.is_revoked(&issued.fingerprint_sha256));

    let reloaded = CertificateAuthority::load(dir.path()).expect("the reloaded CA");
    assert!(reloaded.is_revoked(&issued.fingerprint_sha256));
}

#[test]
fn a_pq_public_key_object_round_trips_and_rejects_misuse() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path().join("ca")).expect("a CA");
    let other = CertificateAuthority::init(dir.path().join("other")).expect("another CA");
    let key = pq_key(9);

    let object = ca
        .sign_pq_public_key("node-1", &key, now(), NODE_CERTIFICATE_TTL_SECONDS)
        .expect("signed");

    assert_eq!(
        verify_pq_public_key(&object, ca.ca_pem(), "node-1", now()).expect("verified"),
        key
    );
    assert!(
        verify_pq_public_key(&object, ca.ca_pem(), "node-2", now()).is_err(),
        "a wrong node id must be rejected"
    );
    assert!(
        verify_pq_public_key(&object, other.ca_pem(), "node-1", now()).is_err(),
        "another CA must be rejected"
    );
    let expired = now() + SignedDuration::from_secs(NODE_CERTIFICATE_TTL_SECONDS + 1);
    assert!(
        verify_pq_public_key(&object, ca.ca_pem(), "node-1", expired).is_err(),
        "an expired object must be rejected"
    );
    let tampered = tamper_extension(&object, &key);
    assert!(
        verify_pq_public_key(&tampered, ca.ca_pem(), "node-1", now()).is_err(),
        "a tampered extension must be rejected"
    );

    let fingerprint = certificate_fingerprint(&object).expect("the fingerprint");
    ca.revoke_certificate(&fingerprint).expect("revoked");
    assert!(
        ca.verify_pq_public_key(&object, "node-1", now()).is_err(),
        "a revoked object must be rejected"
    );

    assert!(
        ca.sign_pq_public_key("node-1", &[1, 2, 3], now(), NODE_CERTIFICATE_TTL_SECONDS)
            .is_err(),
        "a wrong key length must be rejected"
    );
}
