//! The HTTP and SSDP listeners the `UPnP` gateway serves.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::gateway::UpnpGateway;
use crate::protocol::{root_description, soap_action, ssdp_response};

#[derive(Clone)]
struct AppState {
    gateway: Arc<UpnpGateway>,
    location: String,
}

/// The addresses a running responder is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoundAddresses {
    /// The bound SSDP socket.
    pub ssdp: SocketAddr,
    /// The bound HTTP control listener.
    pub http: SocketAddr,
}

/// A listener the responder could not bind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindFailure {
    /// The listener that failed: `UPnP HTTP` or `UPnP SSDP`.
    pub listener: &'static str,
    /// The address it tried to bind.
    pub address: SocketAddr,
    /// Why the bind failed.
    pub reason: String,
}

impl fmt::Display for BindFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "cannot bind {} listener on {}: {}",
            self.listener, self.address, self.reason
        )
    }
}

impl std::error::Error for BindFailure {}

/// A running `UPnP` responder; dropping it stops both listeners.
#[derive(Debug)]
pub struct RunningServer {
    addresses: BoundAddresses,
    shutdown: watch::Sender<bool>,
    http_task: JoinHandle<std::io::Result<()>>,
    ssdp_task: JoinHandle<()>,
}

impl RunningServer {
    /// The addresses the responder is bound to.
    #[must_use]
    pub fn addresses(&self) -> BoundAddresses {
        self.addresses
    }

    /// The bound SSDP socket.
    #[must_use]
    pub fn ssdp_addr(&self) -> SocketAddr {
        self.addresses.ssdp
    }

    /// The bound HTTP control listener.
    #[must_use]
    pub fn http_addr(&self) -> SocketAddr {
        self.addresses.http
    }

    /// Stop the responder and release both sockets.
    pub async fn stop(mut self) {
        let _ = self.shutdown.send(true);
        let _ = (&mut self.http_task).await;
        let _ = (&mut self.ssdp_task).await;
    }

    /// Wait until the HTTP listener stops, returning its error.
    ///
    /// # Errors
    ///
    /// Returns the HTTP listener's error when serving fails.
    pub async fn wait(&mut self) -> std::io::Result<()> {
        match (&mut self.http_task).await {
            Ok(result) => result,
            Err(error) if error.is_cancelled() => Ok(()),
            Err(error) => Err(std::io::Error::other(error.to_string())),
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
        self.http_task.abort();
        self.ssdp_task.abort();
    }
}

/// Bind the HTTP and SSDP listeners and start serving the gateway.
///
/// # Errors
///
/// Returns [`BindFailure`] naming the listener and address when either socket
/// cannot be bound.
pub async fn start(
    gateway: Arc<UpnpGateway>,
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    location_host: &str,
) -> Result<RunningServer, BindFailure> {
    let listener = TcpListener::bind(http_bind)
        .await
        .map_err(|error| bind_failure("UPnP HTTP", http_bind, &error))?;
    let http_addr = listener
        .local_addr()
        .map_err(|error| bind_failure("UPnP HTTP", http_bind, &error))?;
    let socket = std::net::UdpSocket::bind(ssdp_bind)
        .map_err(|error| bind_failure("UPnP SSDP", ssdp_bind, &error))?;
    let ssdp_addr = socket
        .local_addr()
        .map_err(|error| bind_failure("UPnP SSDP", ssdp_bind, &error))?;
    socket
        .set_nonblocking(true)
        .map_err(|error| bind_failure("UPnP SSDP", ssdp_bind, &error))?;
    if ssdp_bind.ip().is_unspecified() {
        let _ =
            socket.join_multicast_v4(&Ipv4Addr::new(239, 255, 255, 250), &Ipv4Addr::UNSPECIFIED);
    }
    let socket = tokio::net::UdpSocket::from_std(socket)
        .map_err(|error| bind_failure("UPnP SSDP", ssdp_bind, &error))?;
    let location = format!("http://{location_host}:{}/rootDesc.xml", http_addr.port());
    let (shutdown, _) = watch::channel(false);

    let ssdp_location = location.clone();
    let mut ssdp_shutdown = shutdown.subscribe();
    let ssdp_task = tokio::spawn(async move {
        let mut buffer = [0_u8; 2048];
        loop {
            tokio::select! {
                _ = ssdp_shutdown.changed() => break,
                received = socket.recv_from(&mut buffer) => {
                    let Ok((size, peer)) = received else {
                        break;
                    };
                    let Ok(text) = std::str::from_utf8(&buffer[..size]) else {
                        continue;
                    };
                    if let Some(reply) = ssdp_response(text, &ssdp_location) {
                        let _ = socket.send_to(reply.as_bytes(), peer).await;
                    }
                }
            }
        }
    });

    let state = AppState { gateway, location };
    let app = Router::new()
        .route("/rootDesc.xml", get(root_description_handler))
        .route("/ctl/IPConn", post(ip_conn_handler))
        .with_state(state);
    let mut http_shutdown = shutdown.subscribe();
    let http_task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = http_shutdown.changed().await;
        })
        .await
    });

    Ok(RunningServer {
        addresses: BoundAddresses {
            ssdp: ssdp_addr,
            http: http_addr,
        },
        shutdown,
        http_task,
        ssdp_task,
    })
}

fn bind_failure(
    listener: &'static str,
    address: SocketAddr,
    error: &std::io::Error,
) -> BindFailure {
    BindFailure {
        listener,
        address,
        reason: error.to_string(),
    }
}

/// Serve the `UPnP` HTTP control endpoint and the SSDP discovery socket.
///
/// # Errors
///
/// Returns the bind error when the HTTP or SSDP socket cannot be opened, or
/// the listener error when serving stops.
pub async fn serve(
    gateway: Arc<UpnpGateway>,
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    location_host: &str,
) -> std::io::Result<()> {
    let mut server = start(gateway, ssdp_bind, http_bind, location_host)
        .await
        .map_err(|failure| std::io::Error::other(failure.to_string()))?;
    server.wait().await
}

async fn root_description_handler(State(state): State<AppState>) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        root_description(&state.location),
    )
}

async fn ip_conn_handler(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: String,
) -> impl IntoResponse {
    let source = match peer.ip() {
        IpAddr::V4(address) => address,
        IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
    };
    let action_header = headers
        .get("soapaction")
        .and_then(|value| value.to_str().ok());
    let action = soap_action(action_header, &body).unwrap_or_default();
    let reply = state.gateway.handle_soap(source, &action, &body).await;
    let status =
        StatusCode::from_u16(reply.http_status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (
        status,
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        reply.body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_core::MockInstanceFirewall;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn gateway() -> Arc<UpnpGateway> {
        Arc::new(UpnpGateway::new(
            Arc::new(MockInstanceFirewall::default()),
            120,
        ))
    }

    #[tokio::test]
    async fn start_binds_ephemeral_loopback_ports_and_answers_http() {
        let server = start(
            gateway(),
            "127.0.0.1:0".parse().expect("address"),
            "127.0.0.1:0".parse().expect("address"),
            "127.0.0.1",
        )
        .await
        .expect("binds");

        let addresses = server.addresses();
        assert!(addresses.http.ip().is_loopback());
        assert!(addresses.ssdp.ip().is_loopback());
        assert_ne!(addresses.http.port(), 0);
        assert_ne!(addresses.ssdp.port(), 0);
        assert_eq!(server.http_addr(), addresses.http);
        assert_eq!(server.ssdp_addr(), addresses.ssdp);

        let mut stream = tokio::net::TcpStream::connect(addresses.http)
            .await
            .expect("connect");
        stream
            .write_all(
                b"GET /rootDesc.xml HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("write");
        let mut response = String::new();
        stream.read_to_string(&mut response).await.expect("read");
        assert!(response.contains("200 OK"), "{response}");
        assert!(response.contains("InternetGatewayDevice"), "{response}");
        assert!(
            response.contains(&format!(
                "<URLBase>http://127.0.0.1:{}/</URLBase>",
                addresses.http.port()
            )),
            "{response}"
        );
        drop(stream);

        server.stop().await;
        assert!(tokio::net::TcpListener::bind(addresses.http).await.is_ok());
    }

    #[tokio::test]
    async fn a_bind_failure_names_the_listener_and_address() {
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = occupied.local_addr().expect("address");

        let failure = start(
            gateway(),
            "127.0.0.1:0".parse().expect("address"),
            address,
            "127.0.0.1",
        )
        .await
        .expect_err("occupied HTTP port is refused");

        assert_eq!(failure.listener, "UPnP HTTP");
        assert_eq!(failure.address, address);
        let message = failure.to_string();
        assert!(message.contains(&address.to_string()), "{message}");
        assert!(message.contains("in use"), "{message}");
    }
}
