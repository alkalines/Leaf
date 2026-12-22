//! TLS material loading and the axum-compatible TLS listener.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::serve::Listener;
use base64::Engine as _;
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

/// Why TLS material could not be loaded or the listener configured.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// A certificate or key file could not be read.
    #[error("reading {path}: {source}")]
    Io {
        /// The file involved.
        path: std::path::PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// A PEM block was malformed or missing.
    #[error("invalid TLS PEM: {0}")]
    Pem(String),
    /// rustls refused the configuration.
    #[error("invalid TLS configuration: {0}")]
    Rustls(String),
    /// A listen address or TLS mode is invalid.
    #[error("invalid data port configuration: {0}")]
    Address(String),
}

/// Install the process-wide rustls crypto provider once.
pub fn install_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// The certificate material the mTLS control endpoint serves with.
#[derive(Debug, Clone)]
pub struct ControlTls {
    /// This node's certificate chain, PEM encoded.
    pub certificate_pem: String,
    /// This node's private key, PEM encoded.
    pub key_pem: String,
    /// The panel CA certificate, PEM encoded.
    pub ca_pem: String,
}

impl ControlTls {
    /// Read the node certificate, its key, and the CA from disk.
    ///
    /// # Errors
    ///
    /// Returns [`TlsError`] when a file cannot be read.
    pub fn from_paths(certificate: &Path, key: &Path, ca: &Path) -> Result<Self, TlsError> {
        Ok(Self {
            certificate_pem: read(certificate)?,
            key_pem: read(key)?,
            ca_pem: read(ca)?,
        })
    }

    /// Build the rustls server configuration requiring a panel client
    /// certificate.
    ///
    /// # Errors
    ///
    /// Returns [`TlsError`] when the PEM or the configuration is invalid.
    pub fn server_config(&self) -> Result<Arc<ServerConfig>, TlsError> {
        install_crypto_provider();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let roots = root_store(&self.ca_pem)?;
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(roots), Arc::clone(&provider))
                .build()
                .map_err(|error| TlsError::Rustls(error.to_string()))?;
        let chain = certificate_chain(&self.certificate_pem)?;
        let key = private_key(&self.key_pem)?;
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| TlsError::Rustls(error.to_string()))?
            .with_client_cert_verifier(verifier)
            .with_single_cert(chain, key)
            .map_err(|error| TlsError::Rustls(error.to_string()))?;
        Ok(Arc::new(config))
    }
}

/// Build a server configuration that requests a client certificate when one is
/// offered but accepts connections without one.
///
/// # Errors
///
/// Returns [`TlsError`] when the PEM or the configuration is invalid.
pub fn optional_client_server_config(
    certificate_pem: &str,
    key_pem: &str,
    ca_pem: &str,
) -> Result<Arc<ServerConfig>, TlsError> {
    install_crypto_provider();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = root_store(ca_pem)?;
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(roots), Arc::clone(&provider))
            .allow_unauthenticated()
            .build()
            .map_err(|error| TlsError::Rustls(error.to_string()))?;
    let chain = certificate_chain(certificate_pem)?;
    let key = private_key(key_pem)?;
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TlsError::Rustls(error.to_string()))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)
        .map_err(|error| TlsError::Rustls(error.to_string()))?;
    Ok(Arc::new(config))
}

/// A TLS stream with the peer certificates it presented.
pub struct TlsConnection {
    stream: tokio_rustls::server::TlsStream<TcpStream>,
    peer_certs: Vec<Vec<u8>>,
}

impl TlsConnection {
    /// The DER certificates the client presented, if any.
    #[must_use]
    pub fn peer_certificates(&self) -> &[Vec<u8>] {
        &self.peer_certs
    }
}

impl AsyncRead for TlsConnection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for TlsConnection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// A TCP listener that completes a TLS handshake before yielding a connection.
pub struct TlsListener {
    listener: TcpListener,
    acceptor: TlsAcceptor,
}

impl TlsListener {
    /// Wrap a bound TCP listener with the server configuration.
    ///
    /// # Errors
    ///
    /// Returns [`TlsError`] when the rustls configuration is invalid.
    pub fn new(listener: TcpListener, config: Arc<ServerConfig>) -> Self {
        Self {
            listener,
            acceptor: TlsAcceptor::from(config),
        }
    }

    /// The local address the listener is bound to.
    ///
    /// # Errors
    ///
    /// Returns the OS error when the address cannot be read.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

impl Listener for TlsListener {
    type Io = TlsConnection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.listener.accept().await {
                Ok((stream, address)) => match self.acceptor.accept(stream).await {
                    Ok(tls) => {
                        let peer_certs =
                            tls.get_ref().1.peer_certificates().map_or_default(|certs| {
                                certs.iter().map(|cert| cert.as_ref().to_vec()).collect()
                            });
                        return (
                            TlsConnection {
                                stream: tls,
                                peer_certs,
                            },
                            address,
                        );
                    }
                    Err(error) => {
                        tracing::debug!(%error, "TLS handshake failed");
                    }
                },
                Err(error) => {
                    tracing::warn!(%error, "accept failed");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Self::local_addr(self)
    }
}

fn read(path: &Path) -> Result<String, TlsError> {
    std::fs::read_to_string(path).map_err(|source| TlsError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Parse a PEM document into a root certificate store.
///
/// # Errors
///
/// Returns [`TlsError::Pem`] when no certificate block is present or a block
/// cannot be decoded, and [`TlsError::Rustls`] when the CA is refused.
pub fn root_store(ca_pem: &str) -> Result<RootCertStore, TlsError> {
    let certs = certificate_chain(ca_pem)?;
    if certs.is_empty() {
        return Err(TlsError::Pem("the CA certificate is missing".to_owned()));
    }
    let mut roots = RootCertStore::empty();
    for cert in certs {
        roots
            .add(cert)
            .map_err(|error| TlsError::Rustls(error.to_string()))?;
    }
    Ok(roots)
}

/// Parse every `CERTIFICATE` block of a PEM document.
///
/// # Errors
///
/// Returns [`TlsError::Pem`] when a block is malformed.
pub fn certificate_chain(pem: &str) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    let mut certificates = Vec::new();
    for (label, body) in blocks(pem) {
        if label != "CERTIFICATE" {
            continue;
        }
        let der = base64::engine::general_purpose::STANDARD
            .decode(body.as_bytes())
            .map_err(|error| TlsError::Pem(error.to_string()))?;
        certificates.push(CertificateDer::from(der));
    }
    Ok(certificates)
}

/// Parse the first private key block of a PEM document.
///
/// # Errors
///
/// Returns [`TlsError::Pem`] when no supported key block is present.
pub fn private_key(pem: &str) -> Result<PrivateKeyDer<'static>, TlsError> {
    for (label, body) in blocks(pem) {
        let der = base64::engine::general_purpose::STANDARD
            .decode(body.as_bytes())
            .map_err(|error| TlsError::Pem(error.to_string()))?;
        match label.as_str() {
            "PRIVATE KEY" => {
                return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der)));
            }
            "RSA PRIVATE KEY" => {
                return Ok(PrivateKeyDer::Pkcs1(PrivatePkcs1KeyDer::from(der)));
            }
            "EC PRIVATE KEY" => {
                return Ok(PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(der)));
            }
            _ => {}
        }
    }
    Err(TlsError::Pem("no private key found".to_owned()))
}

/// Parse a single certificate block into DER bytes.
///
/// # Errors
///
/// Returns [`TlsError::Pem`] when no certificate block is present.
pub fn certificate_der(pem: &str) -> Result<Vec<u8>, TlsError> {
    certificate_chain(pem)?
        .into_iter()
        .next()
        .map(|cert| cert.as_ref().to_vec())
        .ok_or_else(|| TlsError::Pem("no certificate found".to_owned()))
}

fn blocks(pem: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in pem.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("-----BEGIN ") {
            let label = rest.trim_end_matches("-----").trim().to_owned();
            current = Some((label, String::new()));
        } else if trimmed.starts_with("-----END ") {
            if let Some((label, body)) = current.take() {
                blocks.push((label, body));
            }
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(trimmed);
        }
    }
    blocks
}
