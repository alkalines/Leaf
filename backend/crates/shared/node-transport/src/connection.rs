use futures::Stream;
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ServerConfig};
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tonic::transport::{Channel, Endpoint, Uri};
use tower::Service;

use crate::{ExporterBinding, TransportError};

/// How long a TLS handshake may take before the connection is dropped.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Handshaken connections queued for the incoming stream before further
/// handshake tasks wait on the channel.
const INCOMING_CAPACITY: usize = 64;

fn parse_server_name(name: &str) -> Result<ServerName<'static>, TransportError> {
    name.to_owned()
        .try_into()
        .map_err(|_| TransportError::ServerName {
            name: name.to_owned(),
        })
}

/// Dial `addr`, run the hybrid TLS 1.3 handshake as `server_name`, and return
/// the established stream.
///
/// # Errors
///
/// Returns [`TransportError::ServerName`] for an invalid name,
/// [`TransportError::Network`] for a TCP or TLS failure, and
/// [`TransportError::HandshakeTimeout`] when the handshake does not finish in
/// time.
pub async fn connect(
    addr: SocketAddr,
    server_name: &str,
    config: Arc<ClientConfig>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, TransportError> {
    let name = parse_server_name(server_name)?;
    let tcp = TcpStream::connect(addr).await?;
    let connector = TlsConnector::from(config);
    let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, connector.connect(name, tcp))
        .await
        .map_err(|_| TransportError::HandshakeTimeout)??;
    Ok(stream)
}

/// Accept one TCP connection and complete the hybrid TLS 1.3 handshake with
/// the given server configuration.
///
/// # Errors
///
/// Returns [`TransportError::Network`] when the handshake fails and
/// [`TransportError::HandshakeTimeout`] when it does not finish in time.
pub async fn accept(
    stream: TcpStream,
    config: Arc<ServerConfig>,
) -> Result<tokio_rustls::server::TlsStream<TcpStream>, TransportError> {
    let acceptor = TlsAcceptor::from(config);
    let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream))
        .await
        .map_err(|_| TransportError::HandshakeTimeout)??;
    Ok(stream)
}

/// Turn a TCP listener into a stream of accepted TLS connections for tonic's
/// `serve_with_incoming`.
///
/// Each connection handshakes on its own task. A failed or timed-out handshake
/// is logged and skipped, so one bad peer cannot end the stream or block other
/// connections.
pub fn tls_incoming(
    listener: TcpListener,
    config: Arc<ServerConfig>,
) -> impl Stream<Item = Result<tokio_rustls::server::TlsStream<TcpStream>, io::Error>> + Send + 'static
{
    let (sender, receiver) = mpsc::channel(INCOMING_CAPACITY);
    tokio::spawn(async move {
        let acceptor = TlsAcceptor::from(config);
        loop {
            let (tcp, peer) = match listener.accept().await {
                Ok(accepted) => accepted,
                Err(error) => {
                    tracing::warn!(%error, "accepting a node transport connection failed");
                    if sender.send(Err(error)).await.is_err() {
                        break;
                    }
                    continue;
                }
            };
            if sender.is_closed() {
                break;
            }
            let acceptor = acceptor.clone();
            let sender = sender.clone();
            tokio::spawn(async move {
                match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await {
                    Ok(Ok(stream)) => {
                        let _ = sender.send(Ok(stream)).await;
                    }
                    Ok(Err(error)) => {
                        tracing::debug!(%error, %peer, "rejected a node transport handshake");
                    }
                    Err(_) => {
                        tracing::debug!(%peer, "a node transport handshake timed out");
                    }
                }
            });
        }
    });
    tokio_stream::wrappers::ReceiverStream::new(receiver)
}

/// Connect a tonic channel through the hybrid TLS profile.
///
/// The URI host and port choose the TCP destination and the scheme must be
/// `http`: the connector performs the TLS handshake itself, and tonic refuses
/// an `https` URI without its own TLS layer. `server_name` is the name used
/// for certificate verification and SNI.
///
/// # Errors
///
/// Returns [`TransportError::ServerName`] for an invalid name and
/// [`TransportError::Channel`] when tonic cannot establish the channel.
pub async fn connect_channel(
    endpoint: Endpoint,
    server_name: &str,
    config: Arc<ClientConfig>,
) -> Result<Channel, TransportError> {
    let connector = TlsChannelConnector {
        connector: TlsConnector::from(config),
        server_name: parse_server_name(server_name)?,
        captured: None,
    };
    let channel = endpoint.connect_with_connector(connector).await?;
    Ok(channel)
}

/// Connect a tonic channel through the hybrid TLS profile and return the
/// exporter binding of the connection the connector established.
///
/// The body envelope binds its handshake to this exporter, so the caller must
/// use the returned binding with the returned channel. The endpoint scheme
/// must be `http` for the same reason as [`connect_channel`]. A tonic
/// [`Channel`] reconnects on its own after a transport failure; that new
/// connection negotiates a new TLS exporter, so the binding captured here no
/// longer matches it. The caller must treat an envelope handshake failure as a
/// failed connection, drop the cached channel, and dial again to capture the
/// new binding.
///
/// # Errors
///
/// Returns [`TransportError::ServerName`] for an invalid name,
/// [`TransportError::Channel`] when tonic cannot establish the channel, and
/// [`TransportError::ExporterMissing`] when the connection completed without a
/// readable exporter.
pub async fn connect_channel_with_exporter(
    endpoint: Endpoint,
    server_name: &str,
    config: Arc<ClientConfig>,
) -> Result<(Channel, ExporterBinding), TransportError> {
    let captured = Arc::new(Mutex::new(None));
    let connector = TlsChannelConnector {
        connector: TlsConnector::from(config),
        server_name: parse_server_name(server_name)?,
        captured: Some(Arc::clone(&captured)),
    };
    let channel = endpoint.connect_with_connector(connector).await?;
    let binding = captured
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or(TransportError::ExporterMissing)?;
    Ok((channel, binding))
}

#[derive(Clone)]
struct TlsChannelConnector {
    connector: TlsConnector,
    server_name: ServerName<'static>,
    captured: Option<Arc<Mutex<Option<ExporterBinding>>>>,
}

impl Service<Uri> for TlsChannelConnector {
    type Response = TokioIo<tokio_rustls::client::TlsStream<TcpStream>>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let connector = self.connector.clone();
        let server_name = self.server_name.clone();
        let captured = self.captured.clone();
        Box::pin(async move {
            let host = uri.host().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "the endpoint URI has no host")
            })?;
            let port = uri.port_u16().unwrap_or(443);
            let addr = tokio::net::lookup_host((host, port))
                .await?
                .next()
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("{host}:{port} resolved to no address"),
                    )
                })?;
            let tcp = TcpStream::connect(addr).await?;
            let stream =
                tokio::time::timeout(HANDSHAKE_TIMEOUT, connector.connect(server_name, tcp))
                    .await
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::TimedOut, "the TLS handshake timed out")
                    })??;
            if let Some(captured) = captured {
                let binding = crate::client_exporter(&stream).map_err(|error| {
                    io::Error::other(format!("reading the TLS exporter: {error}"))
                })?;
                let mut slot = captured
                    .lock()
                    .map_err(|_| io::Error::other("the exporter slot is poisoned"))?;
                *slot = Some(binding);
            }
            Ok(TokioIo::new(stream))
        })
    }
}
