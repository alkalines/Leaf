//! Certificate, configuration, and connection helpers shared by the transport
//! tests.

use std::sync::Arc;
use std::time::Duration;

use node_transport::{TlsMaterial, TransportError};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use rustls::client::Resumption;
use rustls::crypto::{CryptoProvider, SupportedKxGroup, aws_lc_rs};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use rustls::{ClientConfig, ProtocolVersion, RootCertStore, ServerConfig};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

pub type ClientStream = tokio_rustls::client::TlsStream<TcpStream>;
pub type ServerStream = tokio_rustls::server::TlsStream<TcpStream>;

/// A test certificate authority that issues leaf certificates for both sides.
pub struct TestCa {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl TestCa {
    pub fn new() -> Self {
        let key = KeyPair::generate().expect("a CA key");
        let mut params = CertificateParams::default();
        params
            .distinguished_name
            .push(DnType::CommonName, "Leaf Test CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let ca_pem = params.self_signed(&key).expect("a CA certificate").pem();
        let issuer = Issuer::from_ca_cert_pem(&ca_pem, key).expect("a CA issuer");
        Self { ca_pem, issuer }
    }

    pub fn ca_pem(&self) -> &str {
        &self.ca_pem
    }

    pub fn issue(&self, name: &str, usage: ExtendedKeyUsagePurpose) -> Leaf {
        let key = KeyPair::generate().expect("a leaf key");
        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, name);
        params.subject_alt_names = vec![SanType::DnsName(name.try_into().expect("a DNS name"))];
        params.extended_key_usages = vec![usage];
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.is_ca = IsCa::NoCa;
        let cert = params
            .signed_by(&key, &self.issuer)
            .expect("a signed certificate");
        Leaf {
            cert_pem: cert.pem(),
            key_pem: key.serialize_pem(),
        }
    }
}

/// A PEM certificate and matching private key.
pub struct Leaf {
    pub cert_pem: String,
    pub key_pem: String,
}

impl Leaf {
    pub fn material(&self, ca: &TestCa) -> TlsMaterial {
        TlsMaterial::from_pem(ca.ca_pem(), &self.cert_pem, &self.key_pem).expect("TLS material")
    }
}

pub fn node_leaf(ca: &TestCa) -> Leaf {
    ca.issue("node-1", ExtendedKeyUsagePurpose::ServerAuth)
}

pub fn panel_leaf(ca: &TestCa) -> Leaf {
    ca.issue("panel", ExtendedKeyUsagePurpose::ClientAuth)
}

pub fn fingerprint(cert_pem: &str) -> String {
    let der = CertificateDer::from_pem_slice(cert_pem.as_bytes()).expect("a certificate");
    hex::encode(Sha256::digest(der.as_ref()))
}

pub fn root_store(ca_pem: &str) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
        roots
            .add(cert.expect("a CA certificate"))
            .expect("a trusted CA");
    }
    roots
}

pub fn cert_chain(cert_pem: &str) -> Vec<CertificateDer<'static>> {
    CertificateDer::pem_slice_iter(cert_pem.as_bytes())
        .map(|cert| cert.expect("a certificate"))
        .collect()
}

pub fn private_key(key_pem: &str) -> PrivateKeyDer<'static> {
    let key: PrivateKeyDer<'static> =
        PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).expect("a private key");
    key
}

/// A provider restricted to TLS 1.3 cipher suites and the given key-exchange
/// groups, mirroring the profile without going through the crate.
pub fn provider(kx_groups: Vec<&'static dyn SupportedKxGroup>) -> Arc<CryptoProvider> {
    let mut provider = aws_lc_rs::default_provider();
    provider
        .cipher_suites
        .retain(|suite| suite.version().version == ProtocolVersion::TLSv1_3);
    provider.kx_groups = kx_groups;
    Arc::new(provider)
}

pub fn hybrid_provider() -> Arc<CryptoProvider> {
    provider(vec![aws_lc_rs::kx_group::X25519MLKEM768])
}

/// Build a client configuration by hand so tests can vary the profile.
pub fn client_config_with(
    provider: Arc<CryptoProvider>,
    ca_pem: &str,
    client: Option<(&str, &str)>,
    resumption: Resumption,
    enable_early_data: bool,
) -> Arc<ClientConfig> {
    let builder = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3 support")
        .with_root_certificates(root_store(ca_pem));
    let mut config = match client {
        Some((cert_pem, key_pem)) => builder
            .with_client_auth_cert(cert_chain(cert_pem), private_key(key_pem))
            .expect("a client certificate"),
        None => builder.with_no_client_auth(),
    };
    config.alpn_protocols = vec![b"h2".to_vec()];
    config.resumption = resumption;
    config.enable_early_data = enable_early_data;
    Arc::new(config)
}

/// Build a server configuration by hand that issues TLS 1.3 session tickets,
/// so tests can prove the client profile refuses to resume.
pub fn ticketing_server_config(ca_pem: &str, server: &Leaf) -> Arc<ServerConfig> {
    let provider = hybrid_provider();
    let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(root_store(ca_pem)),
        Arc::clone(&provider),
    )
    .build()
    .expect("a client verifier");
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("TLS 1.3 support")
        .with_client_cert_verifier(verifier)
        .with_single_cert(cert_chain(&server.cert_pem), private_key(&server.key_pem))
        .expect("a server certificate");
    config.alpn_protocols = vec![b"h2".to_vec()];
    config.send_tls13_tickets = 2;
    Arc::new(config)
}

/// Run one client and server handshake against each other on loopback and
/// return both outcomes.
pub async fn connect_pair(
    server_config: Arc<ServerConfig>,
    client_config: Arc<ClientConfig>,
    server_name: &str,
) -> (
    Result<ClientStream, TransportError>,
    Result<ServerStream, TransportError>,
) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a loopback listener");
    let addr = listener.local_addr().expect("a local address");
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("an accepted connection");
        node_transport::accept(tcp, server_config).await
    });
    let client = node_transport::connect(addr, server_name, client_config).await;
    let server = server.await.expect("the server handshake task");
    (client, server)
}

/// Assert that a client whose server-side handshake was refused receives no
/// application bytes: the connection closes or fails instead.
pub async fn assert_no_application_data(stream: &mut ClientStream) {
    let mut buf = [0u8; 1];
    let outcome = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buf)).await;
    match outcome {
        Ok(Ok(0) | Err(_)) => {}
        Ok(Ok(read)) => panic!("a rejected client received {read} application bytes"),
        Err(elapsed) => panic!("a rejected client connection stayed open ({elapsed})"),
    }
}
