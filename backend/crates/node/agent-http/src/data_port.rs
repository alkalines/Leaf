//! The browser-facing data port: console, VNC, and file transfers over a
//! ticket or the panel's client certificate, never actions.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::convert::file_entry_to_api;
use crate::error::{action_error, file_error};
use crate::server::ActionServer;
use crate::tls::{TlsError, TlsListener, certificate_der, optional_client_server_config};
use agent_api as api;
use agent_core::TicketAction;
use agent_core::files::{FileError, RootPath};
use agent_core::provider::{ConsoleInput, ConsoleSession, ExternalId};
use axum::Router;
use axum::extract::connect_info::Connected;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::IncomingStream;
use futures::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as UpstreamMessage;

/// The peer certificates a data-port connection presented.
#[derive(Debug, Clone, Default)]
pub struct DataPeer {
    peer_certs: Vec<Vec<u8>>,
}

impl Connected<IncomingStream<'_, TcpListener>> for DataPeer {
    fn connect_info(_stream: IncomingStream<'_, TcpListener>) -> Self {
        Self::default()
    }
}

impl Connected<IncomingStream<'_, TlsListener>> for DataPeer {
    fn connect_info(stream: IncomingStream<'_, TlsListener>) -> Self {
        Self {
            peer_certs: stream.io().peer_certificates().to_vec(),
        }
    }
}

struct DataPortState {
    server: Arc<ActionServer>,
    panel_certificate: Option<Vec<u8>>,
    upload_limit_bytes: u64,
}

impl DataPortState {
    fn is_panel(&self, peer: &DataPeer) -> bool {
        self.panel_certificate
            .as_ref()
            .is_some_and(|panel| peer.peer_certs.iter().any(|cert| cert == panel))
    }

    fn authorize(
        &self,
        peer: &DataPeer,
        instance: &str,
        action: TicketAction,
        path: Option<&str>,
        ticket: Option<&str>,
    ) -> Result<(), Response> {
        if self.is_panel(peer) {
            return Ok(());
        }
        let Some(tickets) = &self.server.tickets else {
            return Err((StatusCode::FORBIDDEN, "tickets are not configured").into_response());
        };
        let Some(ticket) = ticket.filter(|ticket| !ticket.trim().is_empty()) else {
            return Err((StatusCode::FORBIDDEN, "a ticket is required").into_response());
        };
        tickets
            .verify(ticket, instance, action, path)
            .map(|_| ())
            .map_err(|error| {
                let status = match error {
                    agent_core::TicketError::Throttled { .. } => StatusCode::TOO_MANY_REQUESTS,
                    _ => StatusCode::FORBIDDEN,
                };
                (status, error.to_string()).into_response()
            })
    }
}

fn router(state: Arc<DataPortState>) -> Router {
    Router::new()
        .route("/v1/console/{instance}", get(console))
        .route("/v1/vnc/{instance}", get(vnc))
        .route("/v1/files/{instance}/download", get(download))
        .route("/v1/files/{instance}/upload", post(upload))
        .with_state(state)
}

/// A running data-port listener.
pub struct RunningDataPort {
    /// The address the listener is bound to.
    pub addr: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    join: JoinHandle<Result<(), TlsError>>,
}

impl RunningDataPort {
    /// Stop the listener and wait for it to finish.
    pub async fn shutdown(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        let _ = self.join.await;
    }
}

/// Bind and serve the data port for `endpoint`.
///
/// # Errors
///
/// Returns [`TlsError`] when the listen address, certificate material, or
/// listener configuration is invalid.
pub async fn start_data_port(
    server: Arc<ActionServer>,
    endpoint: &api::DataEndpoint,
    ca_pem: Option<&str>,
    panel_certificate_pem: Option<&str>,
) -> Result<RunningDataPort, TlsError> {
    let addr: SocketAddr = endpoint
        .listen_address
        .parse()
        .map_err(|error| TlsError::Address(format!("`{}`: {error}", endpoint.listen_address)))?;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|source| TlsError::Io {
            path: PathBuf::from(&endpoint.listen_address),
            source,
        })?;
    let addr = listener.local_addr().map_err(|source| TlsError::Io {
        path: PathBuf::from(&endpoint.listen_address),
        source,
    })?;
    let panel_certificate = panel_certificate_pem.map(certificate_der).transpose()?;
    let state = Arc::new(DataPortState {
        upload_limit_bytes: server.upload_limit_bytes,
        server,
        panel_certificate,
    });
    let app = router(state);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

    let join = match endpoint.tls {
        api::DataTlsMode::Certificate => {
            let ca_pem = ca_pem.ok_or_else(|| {
                TlsError::Address("direct mode requires the panel CA certificate".to_owned())
            })?;
            let certificate_path = endpoint.certificate_path.as_deref().ok_or_else(|| {
                TlsError::Address("direct mode requires a certificate path".to_owned())
            })?;
            let key_path = endpoint
                .key_path
                .as_deref()
                .ok_or_else(|| TlsError::Address("direct mode requires a key path".to_owned()))?;
            let certificate_pem = read(certificate_path)?;
            let key_pem = read(key_path)?;
            let config = optional_client_server_config(&certificate_pem, &key_pem, ca_pem)?;
            let listener = TlsListener::new(listener, config);
            tokio::spawn(async move {
                axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<DataPeer>(),
                )
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await
                .map_err(|source| TlsError::Io {
                    path: PathBuf::from("data port listener"),
                    source,
                })
            })
        }
        api::DataTlsMode::External => {
            if !addr.ip().is_loopback() {
                return Err(TlsError::Address(
                    "external mode listens on loopback only".to_owned(),
                ));
            }
            tokio::spawn(async move {
                axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<DataPeer>(),
                )
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await
                .map_err(|source| TlsError::Io {
                    path: PathBuf::from("data port listener"),
                    source,
                })
            })
        }
    };

    Ok(RunningDataPort {
        addr,
        shutdown: Some(shutdown_tx),
        join,
    })
}

/// Watch the configured data endpoint and keep the data port in sync.
pub async fn supervise_data_port(
    server: Arc<ActionServer>,
    pki_dir: PathBuf,
    mut endpoints: watch::Receiver<Option<api::DataEndpoint>>,
) {
    let mut running: Option<RunningDataPort> = None;
    loop {
        let endpoint = endpoints.borrow_and_update().clone();
        match endpoint {
            Some(endpoint) => {
                if running.is_none() {
                    let ca_pem = std::fs::read_to_string(pki_dir.join("ca.pem")).ok();
                    let panel_pem = std::fs::read_to_string(pki_dir.join("panel.pem")).ok();
                    match start_data_port(
                        Arc::clone(&server),
                        &endpoint,
                        ca_pem.as_deref(),
                        panel_pem.as_deref(),
                    )
                    .await
                    {
                        Ok(started) => {
                            tracing::info!(addr = %started.addr, "data port serving");
                            running = Some(started);
                        }
                        Err(error) => {
                            tracing::error!(%error, "the data port could not start");
                        }
                    }
                }
            }
            None => {
                if let Some(started) = running.take() {
                    started.shutdown().await;
                }
            }
        }
        if endpoints.changed().await.is_err() {
            break;
        }
        if let Some(started) = running.take() {
            started.shutdown().await;
        }
    }
    if let Some(started) = running.take() {
        started.shutdown().await;
    }
}

fn read(path: &str) -> Result<String, TlsError> {
    std::fs::read_to_string(Path::new(path)).map_err(|source| TlsError::Io {
        path: PathBuf::from(path),
        source,
    })
}

async fn console(
    State(state): State<Arc<DataPortState>>,
    ConnectInfo(peer): ConnectInfo<DataPeer>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(response) = state.authorize(
        &peer,
        &instance,
        TicketAction::Console,
        None,
        params.get("ticket").map(String::as_str),
    ) {
        return response;
    }
    let id = ExternalId::new(&instance);
    let provider = match state.server.registry.for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    let session = match provider.console(&id).await {
        Ok(session) => session,
        Err(error) => return action_failure(&error),
    };
    ws.on_upgrade(move |socket| bridge_console(socket, session))
}

async fn bridge_console(socket: WebSocket, session: ConsoleSession) {
    let ConsoleSession { output, input } = session;
    let (mut sender, mut receiver) = socket.split();
    let mut output = output;
    loop {
        tokio::select! {
            message = receiver.next() => {
                match message {
                    Some(Ok(WsMessage::Text(text))) => {
                        if input.send(ConsoleInput::Data(text.as_str().as_bytes().to_vec())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Binary(bytes))) => {
                        if input.send(ConsoleInput::Data(bytes.to_vec())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            chunk = output.next() => {
                match chunk {
                    Some(bytes) => {
                        if sender.send(WsMessage::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }
}

async fn vnc(
    State(state): State<Arc<DataPortState>>,
    ConnectInfo(peer): ConnectInfo<DataPeer>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(response) = state.authorize(
        &peer,
        &instance,
        TicketAction::Vnc,
        None,
        params.get("ticket").map(String::as_str),
    ) {
        return response;
    }
    let keymap = params
        .get("keymap")
        .cloned()
        .unwrap_or_else(|| "en-us".to_owned());
    let id = ExternalId::new(&instance);
    let provider = match state.server.registry.console_for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    let session = match provider.open_vnc(&id, &keymap).await {
        Ok(session) => session,
        Err(error) => return action_failure(&error),
    };
    let path = session
        .websocket_path
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| "/".to_owned());
    let path = if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    };
    let upstream = format!("ws://{}:{}{}", session.host, session.port, path);
    ws.on_upgrade(move |socket| bridge_vnc(socket, upstream))
}

async fn bridge_vnc(socket: WebSocket, upstream_url: String) {
    let upstream = match tokio_tungstenite::connect_async(&upstream_url).await {
        Ok((stream, _)) => stream,
        Err(error) => {
            tracing::warn!(%error, url = %upstream_url, "VNC upstream refused");
            return;
        }
    };
    let (mut client_sender, mut client_receiver) = socket.split();
    let (mut upstream_sender, mut upstream_receiver) = upstream.split();
    loop {
        tokio::select! {
            message = client_receiver.next() => {
                match message {
                    Some(Ok(WsMessage::Text(text))) => {
                        if upstream_sender.send(UpstreamMessage::text(text.as_str())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Binary(bytes))) => {
                        if upstream_sender.send(UpstreamMessage::binary(bytes.to_vec())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
            message = upstream_receiver.next() => {
                match message {
                    Some(Ok(UpstreamMessage::Text(text))) => {
                        if client_sender.send(WsMessage::Text(text.as_str().to_owned().into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(UpstreamMessage::Binary(bytes))) => {
                        if client_sender.send(WsMessage::Binary(bytes)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(UpstreamMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

async fn download(
    State(state): State<Arc<DataPortState>>,
    ConnectInfo(peer): ConnectInfo<DataPeer>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some(path) = params.get("path") else {
        return (StatusCode::BAD_REQUEST, "a path is required").into_response();
    };
    if let Err(response) = state.authorize(
        &peer,
        &instance,
        TicketAction::Download,
        Some(path),
        params.get("ticket").map(String::as_str),
    ) {
        return response;
    }
    let path = match RootPath::parse(path) {
        Ok(path) => path,
        Err(error) => return file_failure(&error),
    };
    let id = ExternalId::new(&instance);
    let provider = match state.server.registry.files_for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    let token = params
        .get("ticket")
        .filter(|ticket| !ticket.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "panel-certificate".to_owned());
    match provider.download_file(&id, &path, &token).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/octet-stream"),
            )],
            bytes,
        )
            .into_response(),
        Err(error) => file_failure(&error),
    }
}

async fn upload(
    State(state): State<Arc<DataPortState>>,
    ConnectInfo(peer): ConnectInfo<DataPeer>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> Response {
    let Some(path) = params.get("path") else {
        return (StatusCode::BAD_REQUEST, "a path is required").into_response();
    };
    if let Err(response) = state.authorize(
        &peer,
        &instance,
        TicketAction::Upload,
        Some(path),
        params.get("ticket").map(String::as_str),
    ) {
        return response;
    }
    let path = match RootPath::parse(path) {
        Ok(path) => path,
        Err(error) => return file_failure(&error),
    };
    let size = u64::try_from(body.len()).unwrap_or(u64::MAX);
    let limit = match agent_core::check_upload_size(state.upload_limit_bytes, 0, size) {
        Ok(limit) => limit,
        Err(error) => return file_failure(&error),
    };
    let id = ExternalId::new(&instance);
    let provider = match state.server.registry.files_for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    let token = params
        .get("ticket")
        .filter(|ticket| !ticket.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "panel-certificate".to_owned());
    match provider.upload_file(&id, &path, &body, &token, limit).await {
        Ok(entry) => axum::Json(serde_json::json!({
            "entry": file_entry_to_api(entry),
        }))
        .into_response(),
        Err(error) => file_failure(&error),
    }
}

fn action_failure(error: &leaf_kernel::error::DomainError) -> Response {
    let status = match error {
        leaf_kernel::error::DomainError::NotFound { .. } => StatusCode::NOT_FOUND,
        leaf_kernel::error::DomainError::Forbidden => StatusCode::FORBIDDEN,
        leaf_kernel::error::DomainError::Validation { .. } => StatusCode::BAD_REQUEST,
        _ => StatusCode::BAD_GATEWAY,
    };
    let error = action_error(error);
    (status, axum::Json(error)).into_response()
}

fn file_failure(error: &FileError) -> Response {
    let status = match error {
        FileError::InvalidPath(_) | FileError::InvalidPermissions(_) => StatusCode::BAD_REQUEST,
        FileError::NotFound(_) => StatusCode::NOT_FOUND,
        FileError::AlreadyExists(_) | FileError::NotEditable(_) => StatusCode::CONFLICT,
        FileError::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
        FileError::TransferRefused(_) => StatusCode::FORBIDDEN,
        FileError::Unsupported(_) => StatusCode::NOT_IMPLEMENTED,
        FileError::Provider(_) => StatusCode::BAD_GATEWAY,
    };
    (status, axum::Json(file_error(error))).into_response()
}
