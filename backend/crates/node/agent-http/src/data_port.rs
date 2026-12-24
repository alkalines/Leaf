//! The browser-facing data port: console, VNC, and file transfers over a
//! browser ticket or a panel E2EE session, never actions.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::convert::file_entry_to_api;
use crate::error::{action_error, file_error};
use crate::server::ActionServer;
use crate::tls::{TlsError, TlsListener, optional_client_server_config};
use agent_api as api;
use agent_core::TicketAction;
use agent_core::files::{FileError, RootPath};
use agent_core::provider::{ConsoleInput, ConsoleSession, ExternalId};
use axum::Json;
use axum::Router;
use axum::extract::connect_info::Connected;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::IncomingStream;
use base64::Engine as _;
use futures::{SinkExt, StreamExt};
use leaf_kernel::clock::{Clock as _, SystemClock};
use pq_envelope::{Envelope, Hello, Session, new_request_id, open_stream, seal_stream};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as UpstreamMessage;

/// The data-port connection metadata; the peer certificate alone is not
/// trusted for relay access. Access comes from a signed browser ticket or an
/// authenticated panel E2EE session.
#[derive(Debug, Clone, Default)]
pub struct DataPeer;

impl Connected<IncomingStream<'_, TcpListener>> for DataPeer {
    fn connect_info(_stream: IncomingStream<'_, TcpListener>) -> Self {
        Self
    }
}

impl Connected<IncomingStream<'_, TlsListener>> for DataPeer {
    fn connect_info(_stream: IncomingStream<'_, TlsListener>) -> Self {
        Self
    }
}

struct DataPortState {
    server: Arc<ActionServer>,
    upload_limit_bytes: u64,
}

impl DataPortState {
    fn verify_ticket(
        &self,
        instance: &str,
        action: TicketAction,
        path: Option<&str>,
        ticket: &str,
    ) -> Result<(), Response> {
        let Some(tickets) = &self.server.tickets else {
            return Err((StatusCode::FORBIDDEN, "tickets are not configured").into_response());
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

    fn panel_session(&self, session_id: Option<&str>) -> Result<Option<Arc<Session>>, Response> {
        let Some(session_id) = session_id.filter(|id| !id.trim().is_empty()) else {
            return Ok(None);
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(session_id)
            .map_err(|_| (StatusCode::FORBIDDEN, "invalid session id").into_response())?;
        let id: [u8; 16] = bytes
            .try_into()
            .map_err(|_| (StatusCode::FORBIDDEN, "invalid session id").into_response())?;
        let Some(e2ee) = self.server.e2ee() else {
            return Err((StatusCode::FORBIDDEN, "E2EE is not configured").into_response());
        };
        let session = e2ee
            .sessions()
            .get(&id)
            .ok_or_else(|| (StatusCode::FORBIDDEN, "unknown session").into_response())?;
        if session.role() != pq_envelope::Role::Responder
            || session.node_id() != e2ee.node_id()
            || session.peer_fingerprint() != e2ee.panel().fingerprint()
        {
            return Err((StatusCode::FORBIDDEN, "session is not the panel's").into_response());
        }
        Ok(Some(session))
    }
}

fn router(state: Arc<DataPortState>) -> Router {
    Router::new()
        .route("/v1/session", post(session_handshake))
        .route("/v1/console/{instance}", get(console))
        .route("/v1/vnc/{instance}", get(vnc))
        .route("/v1/files/{instance}/download", get(download))
        .route("/v1/files/{instance}/upload", post(upload))
        .with_state(state)
}

async fn session_handshake(
    State(state): State<Arc<DataPortState>>,
    body: axum::body::Bytes,
) -> Response {
    let Some(e2ee) = state.server.e2ee() else {
        return (StatusCode::FORBIDDEN, "E2EE is not configured").into_response();
    };
    let hello: Hello = match serde_json::from_slice(&body) {
        Ok(hello) => hello,
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    };
    match e2ee.handshake(&hello) {
        Ok(reply) => match serde_json::to_vec(&reply) {
            Ok(bytes) => (
                StatusCode::OK,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                bytes,
            )
                .into_response(),
            Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        },
        Err(error) => (StatusCode::FORBIDDEN, error.to_string()).into_response(),
    }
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
    let state = Arc::new(DataPortState {
        upload_limit_bytes: server.upload_limit_bytes,
        server,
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
                    match start_data_port(Arc::clone(&server), &endpoint, ca_pem.as_deref()).await {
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

fn ticket_param(params: &HashMap<String, String>) -> Option<&str> {
    params
        .get("ticket")
        .map(String::as_str)
        .filter(|ticket| !ticket.trim().is_empty())
}

fn session_param(params: &HashMap<String, String>) -> Option<&str> {
    params
        .get("session_id")
        .map(String::as_str)
        .filter(|session| !session.trim().is_empty())
}

async fn console(
    State(state): State<Arc<DataPortState>>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    let ticket = ticket_param(&params);
    let panel_session = if ticket.is_none() {
        match state.panel_session(session_param(&params)) {
            Ok(Some(session)) => Some(session),
            Ok(None) => {
                return (StatusCode::FORBIDDEN, "a ticket or session is required").into_response();
            }
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Some(ticket) = ticket
        && let Err(response) = state.verify_ticket(&instance, TicketAction::Console, None, ticket)
    {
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
    match panel_session {
        Some(crypto) => {
            ws.on_upgrade(move |socket| bridge_console_sealed_session(socket, crypto, session))
        }
        None => ws.on_upgrade(move |socket| bridge_console(socket, session)),
    }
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

async fn bridge_console_sealed_session(
    socket: WebSocket,
    crypto: Arc<Session>,
    session: ConsoleSession,
) {
    let ConsoleSession { output, input } = session;
    let (mut sender, mut receiver) = socket.split();
    let mut output = output;
    loop {
        tokio::select! {
            message = receiver.next() => {
                let bytes = match message {
                    Some(Ok(WsMessage::Text(text))) => text.as_str().as_bytes().to_vec(),
                    Some(Ok(WsMessage::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(envelope) = Envelope::from_json(&bytes) else { break; };
                let now_ms = SystemClock.now().as_millisecond();
                let Ok(opened) = crypto.open(&envelope, now_ms) else { break; };
                if input
                    .send(ConsoleInput::Data(opened.plaintext))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            chunk = output.next() => {
                match chunk {
                    Some(bytes) => {
                        let now_ms = SystemClock.now().as_millisecond();
                        let Ok(envelope) = crypto.seal(&new_request_id(), &bytes, now_ms) else { break; };
                        let Ok(text) = serde_json::to_string(&envelope) else { break; };
                        if sender.send(WsMessage::Text(text.into())).await.is_err() {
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
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    let ticket = ticket_param(&params);
    let panel_session = if ticket.is_none() {
        match state.panel_session(session_param(&params)) {
            Ok(Some(session)) => Some(session),
            Ok(None) => {
                return (StatusCode::FORBIDDEN, "a ticket or session is required").into_response();
            }
            Err(response) => return response,
        }
    } else {
        None
    };
    if let Some(ticket) = ticket
        && let Err(response) = state.verify_ticket(&instance, TicketAction::Vnc, None, ticket)
    {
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
    match panel_session {
        Some(crypto) => ws.on_upgrade(move |socket| bridge_vnc_sealed(socket, upstream, crypto)),
        None => ws.on_upgrade(move |socket| bridge_vnc(socket, upstream)),
    }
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

async fn bridge_vnc_sealed(socket: WebSocket, upstream_url: String, crypto: Arc<Session>) {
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
                let bytes = match message {
                    Some(Ok(WsMessage::Text(text))) => text.as_str().as_bytes().to_vec(),
                    Some(Ok(WsMessage::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(WsMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(envelope) = Envelope::from_json(&bytes) else { break; };
                let now_ms = SystemClock.now().as_millisecond();
                let Ok(opened) = crypto.open(&envelope, now_ms) else { break; };
                if upstream_sender
                    .send(UpstreamMessage::binary(opened.plaintext))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            message = upstream_receiver.next() => {
                let plaintext = match message {
                    Some(Ok(UpstreamMessage::Text(text))) => text.as_str().as_bytes().to_vec(),
                    Some(Ok(UpstreamMessage::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(UpstreamMessage::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let now_ms = SystemClock.now().as_millisecond();
                let Ok(envelope) = crypto.seal(&new_request_id(), &plaintext, now_ms) else { break; };
                let Ok(text) = serde_json::to_string(&envelope) else { break; };
                if client_sender.send(WsMessage::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct PathRequest {
    path: String,
}

#[derive(Debug, serde::Deserialize)]
struct SealedUpload {
    path: String,
    frames: Vec<Envelope>,
}

async fn download(
    State(state): State<Arc<DataPortState>>,
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> Response {
    let id = ExternalId::new(&instance);
    if let Some(session_id) = session_param(&params) {
        let session = match state.panel_session(Some(session_id)) {
            Ok(Some(session)) => session,
            Ok(None) => return (StatusCode::FORBIDDEN, "unknown session").into_response(),
            Err(response) => return response,
        };
        let now_ms = SystemClock.now().as_millisecond();
        let envelope = match Envelope::from_json(&body) {
            Ok(envelope) => envelope,
            Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
        };
        let opened = match session.open(&envelope, now_ms) {
            Ok(opened) => opened,
            Err(error) => return (StatusCode::FORBIDDEN, error.to_string()).into_response(),
        };
        let request: PathRequest = match serde_json::from_slice(&opened.plaintext) {
            Ok(request) => request,
            Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
        };
        let path = match RootPath::parse(&request.path) {
            Ok(path) => path,
            Err(error) => return file_failure(&error),
        };
        let provider = match state.server.registry.files_for_instance(&id).await {
            Ok(provider) => provider,
            Err(error) => return action_failure(&error),
        };
        return match provider.download_file(&id, &path, session_id).await {
            Ok(bytes) => match seal_stream(&session, &bytes, now_ms) {
                Ok(frames) => Json(frames).into_response(),
                Err(error) => {
                    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
                }
            },
            Err(error) => file_failure(&error),
        };
    }
    let Some(path) = params.get("path") else {
        return (StatusCode::BAD_REQUEST, "a path is required").into_response();
    };
    let Some(ticket) = ticket_param(&params) else {
        return (StatusCode::FORBIDDEN, "a ticket or session is required").into_response();
    };
    if let Err(response) =
        state.verify_ticket(&instance, TicketAction::Download, Some(path), ticket)
    {
        return response;
    }
    let path = match RootPath::parse(path) {
        Ok(path) => path,
        Err(error) => return file_failure(&error),
    };
    let provider = match state.server.registry.files_for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    match provider.download_file(&id, &path, ticket).await {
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
    AxumPath(instance): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> Response {
    let id = ExternalId::new(&instance);
    if let Some(session_id) = session_param(&params) {
        let session = match state.panel_session(Some(session_id)) {
            Ok(Some(session)) => session,
            Ok(None) => return (StatusCode::FORBIDDEN, "unknown session").into_response(),
            Err(response) => return response,
        };
        let now_ms = SystemClock.now().as_millisecond();
        let upload: SealedUpload = match serde_json::from_slice(&body) {
            Ok(upload) => upload,
            Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
        };
        let content = match open_stream(&session, &upload.frames, now_ms) {
            Ok(content) => content,
            Err(error) => return (StatusCode::FORBIDDEN, error.to_string()).into_response(),
        };
        let path = match RootPath::parse(&upload.path) {
            Ok(path) => path,
            Err(error) => return file_failure(&error),
        };
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let limit = match agent_core::check_upload_size(state.upload_limit_bytes, 0, size) {
            Ok(limit) => limit,
            Err(error) => return file_failure(&error),
        };
        let provider = match state.server.registry.files_for_instance(&id).await {
            Ok(provider) => provider,
            Err(error) => return action_failure(&error),
        };
        return match provider
            .upload_file(&id, &path, &content, session_id, limit)
            .await
        {
            Ok(entry) => {
                let json = serde_json::json!({ "entry": file_entry_to_api(entry) });
                match serde_json::to_vec(&json)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| {
                        seal_stream(&session, &bytes, now_ms).map_err(|error| error.to_string())
                    }) {
                    Ok(frames) => Json(frames).into_response(),
                    Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
                }
            }
            Err(error) => file_failure(&error),
        };
    }
    let Some(path) = params.get("path") else {
        return (StatusCode::BAD_REQUEST, "a path is required").into_response();
    };
    let Some(ticket) = ticket_param(&params) else {
        return (StatusCode::FORBIDDEN, "a ticket or session is required").into_response();
    };
    if let Err(response) = state.verify_ticket(&instance, TicketAction::Upload, Some(path), ticket)
    {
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
    let provider = match state.server.registry.files_for_instance(&id).await {
        Ok(provider) => provider,
        Err(error) => return action_failure(&error),
    };
    match provider.upload_file(&id, &path, &body, ticket, limit).await {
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
