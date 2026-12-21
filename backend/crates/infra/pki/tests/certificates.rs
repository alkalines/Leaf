//! Issue and verify round trips for the certificate authority.
//!
//! Verification goes through rustls, the same verifier the agent's mTLS uses, so
//! a certificate that passes here passes on the wire.

use std::path::Path;
use std::sync::Arc;

use pki::CertificateAuthority;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::server::WebPkiClientVerifier;
use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection};
use tempfile::TempDir;

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn dir() -> TempDir {
    TempDir::new().expect("a temporary directory")
}

fn pem_cert(path: &Path) -> CertificateDer<'static> {
    let pem = std::fs::read(path).expect("the issued certificate");
    let mut cursor = std::io::Cursor::new(pem);

    rustls_pemfile::certs(&mut cursor)
        .next()
        .expect("a certificate")
        .expect("a valid certificate")
}

fn pem_key(path: &Path) -> PrivateKeyDer<'static> {
    let pem = std::fs::read(path).expect("the issued key");
    let mut cursor = std::io::Cursor::new(pem);

    rustls_pemfile::private_key(&mut cursor)
        .expect("a key")
        .expect("a valid key")
}

fn roots(ca_pem: &str) -> Arc<RootCertStore> {
    let mut store = RootCertStore::empty();
    let mut cursor = std::io::Cursor::new(ca_pem.as_bytes());
    for cert in rustls_pemfile::certs(&mut cursor) {
        store
            .add(cert.expect("a CA certificate"))
            .expect("a usable root");
    }

    Arc::new(store)
}

/// Run a handshake and report the error either side produced, if any.
fn handshake(
    server_cert: &Path,
    server_key: &Path,
    ca_pem: &str,
    client: Option<(&Path, &Path)>,
) -> Result<(), rustls::Error> {
    let client_config = match client {
        Some((cert, key)) => ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("the provider supports the default versions")
            .with_root_certificates(roots(ca_pem))
            .with_client_auth_cert(vec![pem_cert(cert)], pem_key(key))
            .expect("the client certificate is usable"),
        None => ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("the provider supports the default versions")
            .with_root_certificates(roots(ca_pem))
            .with_no_client_auth(),
    };

    let server_config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("the provider supports the default versions")
        .with_client_cert_verifier(
            WebPkiClientVerifier::builder_with_provider(roots(ca_pem), provider())
                .build()
                .expect("a client verifier"),
        )
        .with_single_cert(vec![pem_cert(server_cert)], pem_key(server_key))
        .expect("the server certificate is usable");

    let mut client = ClientConnection::new(
        Arc::new(client_config),
        ServerName::try_from("node-1").expect("a name"),
    )
    .expect("a client connection");
    let mut server = ServerConnection::new(Arc::new(server_config)).expect("a server connection");

    for _ in 0..8 {
        pump_client_to_server(&mut client, &mut server)?;
        pump_server_to_client(&mut server, &mut client)?;

        if !client.is_handshaking() && !server.is_handshaking() {
            return Ok(());
        }
    }

    Err(rustls::Error::General(
        "the handshake never completed".to_owned(),
    ))
}

/// Copy the pending TLS records from the client into the server.
fn pump_client_to_server(
    client: &mut ClientConnection,
    server: &mut ServerConnection,
) -> Result<(), rustls::Error> {
    let mut buffer = Vec::new();
    while client.wants_write() {
        if client.write_tls(&mut buffer).unwrap_or(0) == 0 {
            break;
        }
    }

    let mut cursor = std::io::Cursor::new(buffer);
    while server.read_tls(&mut cursor).unwrap_or(0) > 0 {}
    server.process_new_packets().map(|_| ())
}

/// Copy the pending TLS records from the server into the client.
fn pump_server_to_client(
    server: &mut ServerConnection,
    client: &mut ClientConnection,
) -> Result<(), rustls::Error> {
    let mut buffer = Vec::new();
    while server.wants_write() {
        if server.write_tls(&mut buffer).unwrap_or(0) == 0 {
            break;
        }
    }

    let mut cursor = std::io::Cursor::new(buffer);
    while client.read_tls(&mut cursor).unwrap_or(0) > 0 {}
    client.process_new_packets().map(|_| ())
}

#[test]
fn a_node_certificate_verifies_against_the_ca() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a new CA");
    let node = ca.issue_node_cert("node-1").expect("a node certificate");
    let client = ca
        .issue_panel_client_cert("panel")
        .expect("a client certificate");

    handshake(
        &node.cert_path,
        &node.key_path,
        ca.ca_pem(),
        Some((&client.cert_path, &client.key_path)),
    )
    .expect("a node and a client from the same CA complete the handshake");
}

#[test]
fn a_client_certificate_from_another_ca_is_refused() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path().join("good")).expect("a new CA");
    let other = CertificateAuthority::init(dir.path().join("other")).expect("a second CA");

    let node = ca.issue_node_cert("node-1").expect("a node certificate");
    let stranger = other
        .issue_panel_client_cert("stranger")
        .expect("a client certificate");

    let error = handshake(
        &node.cert_path,
        &node.key_path,
        ca.ca_pem(),
        Some((&stranger.cert_path, &stranger.key_path)),
    )
    .expect_err("a client from another CA is refused");

    assert!(
        matches!(error, rustls::Error::InvalidCertificate(_)),
        "{error}"
    );
}

#[test]
fn a_client_without_a_certificate_is_refused() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a new CA");
    let node = ca.issue_node_cert("node-1").expect("a node certificate");

    let error = handshake(&node.cert_path, &node.key_path, ca.ca_pem(), None)
        .expect_err("a client without a certificate is refused");

    // The server rejects a client that presents nothing; rustls reports it as
    // `NoCertificatesPresented` rather than an invalid certificate.
    assert!(
        matches!(error, rustls::Error::NoCertificatesPresented),
        "{error}"
    );
}

#[test]
fn the_ca_reloads_from_disk() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a new CA");
    let first = ca.issue_node_cert("node-1").expect("a node certificate");

    let reloaded = CertificateAuthority::load(dir.path()).expect("the stored CA");
    let second = reloaded
        .issue_node_cert("node-2")
        .expect("a node certificate");

    assert!(first.cert_path.exists());
    assert!(second.cert_path.exists());
    assert_eq!(reloaded.ca_pem(), ca.ca_pem());
}

#[test]
fn load_or_init_keeps_an_existing_ca() {
    let dir = dir();
    let first = CertificateAuthority::load_or_init(dir.path()).expect("a new CA");
    let second = CertificateAuthority::load_or_init(dir.path()).expect("the same CA");

    assert_eq!(first.ca_pem(), second.ca_pem());
}

#[test]
fn signs_a_node_csr_into_a_certificate_verifying_against_the_ca() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a new CA");
    let key = rcgen::KeyPair::generate().expect("a node key");
    let mut params = rcgen::CertificateParams::default();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "attacker");
    params.subject_alt_names = vec![rcgen::SanType::DnsName(
        "evil.example.com".try_into().expect("a dns name"),
    )];
    let csr = params
        .serialize_request(&key)
        .expect("a CSR")
        .pem()
        .expect("PEM");

    let issued = ca
        .sign_node_csr(
            "node-1",
            &csr,
            jiff::Timestamp::now(),
            pki::NODE_CERTIFICATE_TTL_SECONDS,
        )
        .expect("signed");
    let cert_pem = issued.certificate_pem;
    let cert_path = dir.path().join("node-1.pem");
    let key_path = dir.path().join("node-1-key.pem");
    std::fs::write(&cert_path, cert_pem.as_bytes()).expect("cert");
    std::fs::write(&key_path, key.serialize_pem().as_bytes()).expect("key");
    let client = ca
        .issue_panel_client_cert("panel")
        .expect("a client certificate");

    handshake(
        &cert_path,
        &key_path,
        ca.ca_pem(),
        Some((&client.cert_path, &client.key_path)),
    )
    .expect("the signed certificate verifies for node-1");
}

#[test]
fn rejects_a_malformed_csr() {
    let dir = dir();
    let ca = CertificateAuthority::init(dir.path()).expect("a new CA");

    assert!(
        ca.sign_node_csr(
            "node-1",
            "not a csr",
            "2026-12-21T10:00:00Z".parse().expect("a valid instant"),
            pki::NODE_CERTIFICATE_TTL_SECONDS,
        )
        .is_err()
    );
}
