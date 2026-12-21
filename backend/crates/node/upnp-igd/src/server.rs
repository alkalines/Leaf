//! The HTTP and SSDP listeners the `UPnP` gateway serves.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};

use crate::gateway::UpnpGateway;
use crate::protocol::{root_description, soap_action, ssdp_response};

#[derive(Clone)]
struct AppState {
    gateway: Arc<UpnpGateway>,
    location: String,
}

/// Serve the `UPnP` HTTP control endpoint and the SSDP discovery socket.
///
/// # Errors
///
/// Returns the bind error when the HTTP or SSDP socket cannot be opened.
pub async fn serve(
    gateway: Arc<UpnpGateway>,
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    location_host: &str,
) -> std::io::Result<()> {
    let location = format!("http://{location_host}:{}/rootDesc.xml", http_bind.port());
    let listener = tokio::net::TcpListener::bind(http_bind).await?;
    let socket = std::net::UdpSocket::bind(ssdp_bind)?;
    socket.set_nonblocking(true)?;
    if ssdp_bind.ip().is_unspecified() {
        let _ =
            socket.join_multicast_v4(&Ipv4Addr::new(239, 255, 255, 250), &Ipv4Addr::UNSPECIFIED);
    }
    let socket = tokio::net::UdpSocket::from_std(socket)?;
    let ssdp_location = location.clone();
    tokio::spawn(async move {
        let mut buffer = [0_u8; 2048];
        loop {
            let Ok((size, peer)) = socket.recv_from(&mut buffer).await else {
                break;
            };
            let Ok(text) = std::str::from_utf8(&buffer[..size]) else {
                continue;
            };
            if let Some(reply) = ssdp_response(text, &ssdp_location) {
                let _ = socket.send_to(reply.as_bytes(), peer).await;
            }
        }
    });

    let state = AppState { gateway, location };
    let app = Router::new()
        .route("/rootDesc.xml", get(root_description_handler))
        .route("/ctl/IPConn", post(ip_conn_handler))
        .with_state(state);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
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
