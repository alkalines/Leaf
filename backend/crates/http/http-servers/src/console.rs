//! `/servers/{id}` console subresources: VNC keymap, VNC password, opening a
//! VNC session, the console session history, and the VNC websocket proxy.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_servers::{ConsoleSession, ServerKind, ServerStatus};
use futures::{SinkExt, StreamExt};
use http_core::{
    ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use app_servers::service::Actor as ServiceActor;

use crate::{ServerView, parse_server, view};

/// The server's VNC keymap as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct KeymapView {
    /// The configured keymap.
    pub keymap: String,
}

/// What a caller posts to change the VNC keymap.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct KeymapRequest {
    /// A keymap from the node-supported list.
    pub keymap: String,
}

/// What a caller posts to set the VNC password.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VncPasswordRequest {
    /// The new VNC password.
    pub password: String,
}

/// One VNC session as the browser attaches to it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VncSessionView {
    /// The host the browser connects to.
    pub host: String,
    /// The VNC port.
    pub port: u16,
    /// The session password.
    pub password: String,
    /// The keymap the session uses.
    pub keymap: String,
    /// The websocket path, when the node serves one.
    pub websocket_path: Option<String>,
}

/// The node's data URL and ticket for a console, VNC, or file action.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DataPortTicketView {
    /// The browser-reachable node data URL with the ticket attached.
    pub url: String,
    /// The single-use ticket.
    pub ticket: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: i64,
}

impl From<domain_nodes::DataPortTicket> for DataPortTicketView {
    fn from(ticket: domain_nodes::DataPortTicket) -> Self {
        Self {
            url: ticket.url,
            ticket: ticket.ticket,
            expires_at_unix_ms: ticket.expires_at_unix_ms,
        }
    }
}

/// One recorded console session.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ConsoleSessionView {
    /// The session id.
    pub id: String,
    /// The server id.
    pub server_id: String,
    /// The VNC host.
    pub host: String,
    /// The VNC port.
    pub port: u16,
    /// The keymap the session used.
    pub keymap: String,
    /// When the session opened.
    pub started_at: String,
    /// When the session closed, when it has.
    pub ended_at: Option<String>,
    /// How long the session ran, in seconds.
    pub duration_seconds: i64,
}
/// The filters, sort, and page of console session history.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsoleSessionQuery {
    /// Only sessions whose host contains this text, ignoring case.
    pub host: Option<String>,
    /// Sort key: `started_at`, `id`, `server_id`, or `host`; defaults to `started_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the host or keymap.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /servers/{id}/vnc/keymap`: the server's VNC keymap.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/vnc/keymap",
    operation_id = "getServerVncKeymap",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = KeymapView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn get_keymap(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<KeymapView>, ApiError> {
    let id = parse_server(&id)?;
    let (server, _) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;

    Ok(Json(KeymapView {
        keymap: server.vnc_keymap().to_owned(),
    }))
}

/// `PUT /servers/{id}/vnc/keymap`: change the server's VNC keymap.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for an unsupported keymap.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/vnc/keymap",
    operation_id = "setServerVncKeymap",
    request_body = KeymapRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = KeymapView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "unsupported keymap"))
)]
pub async fn set_keymap(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<KeymapRequest>,
) -> Result<Json<KeymapView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_vnc_keymap(actor, id, request.keymap)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(KeymapView {
        keymap: server.vnc_keymap().to_owned(),
    }))
}

/// `PUT /servers/{id}/vnc/password`: set the server's VNC password.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for a blank password.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/vnc/password",
    operation_id = "setServerVncPassword",
    request_body = VncPasswordRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_password(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<VncPasswordRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_vnc_password(actor, id, request.password)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/vnc/sessions`: open a VNC session for a running VM.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when the VM is not running,
/// and `422` when the server is not a VM or the node does not serve VNC.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/vnc/sessions",
    operation_id = "openServerVncSession",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = VncSessionView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "unsupported"))
)]
pub async fn open_session(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<VncSessionView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[domain_access::ServerPermission::ControlConsole],
    )
    .await?;
    let session = state
        .servers
        .open_vnc_session(actor, id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(VncSessionView {
        host: session.host,
        port: session.port,
        password: session.password,
        keymap: session.keymap,
        websocket_path: session.websocket_path,
    }))
}

/// `GET /servers/{id}/console-sessions`: recorded console sessions.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/console-sessions",
    operation_id = "listServerConsoleSessions",
    params(("id" = String, description = "The server id"), ConsoleSessionQuery),
    responses((status = 200, body = http_core::PageOf<ConsoleSessionView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn list_sessions(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ConsoleSessionQuery>,
) -> Result<Json<Page<ConsoleSessionView>>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    let host = text_filter(query.host.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "started_at",
        &["started_at", "id", "server_id", "host"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let sessions = state
        .servers
        .console_sessions(actor, id)
        .await
        .map_err(ApiError::from)?;
    let now = jiff::Timestamp::now();
    let mut views: Vec<ConsoleSessionView> = sessions
        .iter()
        .map(|session| session_view(session, now))
        .filter(|view| text_matches(&view.host, host.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        "server_id" => view.server_id.clone(),
        "host" => view.host.clone(),
        _ => view.started_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.host, view.keymap)
    })))
}

fn session_view(session: &ConsoleSession, now: jiff::Timestamp) -> ConsoleSessionView {
    ConsoleSessionView {
        id: session.id().to_string(),
        server_id: session.server_id().to_string(),
        host: session.host().to_owned(),
        port: session.port(),
        keymap: session.keymap().to_owned(),
        started_at: session.started_at().to_string(),
        ended_at: session.ended_at().map(|at| at.to_string()),
        duration_seconds: session.duration_seconds(now),
    }
}

/// `GET /servers/{id}/vnc`: the VNC websocket proxied through the panel.
///
/// The panel opens the VNC session with the node (applying the stored keymap
/// and password), connects to the node's VNC websocket, and relays bytes
/// between the browser's noVNC client and the node.
///
/// # Errors
/// Returns `404` for a server the caller may not see, `429` when the server
/// exceeds its websocket allowance, `409` when the VM is not running, `422`
/// for a non-VM, and `400` for a non-websocket request.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/vnc",
    operation_id = "openServerVnc",
    params(("id" = String, description = "The server id")),
    responses(
        (status = 101, description = "WebSocket VNC stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 409, description = "server is not running"),
        (status = 422, description = "not a virtual machine"),
        (status = 429, description = "rate limited")
    )
)]
pub async fn vnc_proxy(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let id = parse_server(&id)?;
    let (server, access) = state.server_access(user.id, &user.permissions, id).await?;
    let authorized = access.allows(domain_access::ServerPermission::WebsocketConnect)
        && access.allows(domain_access::ServerPermission::ControlConsole);
    state.check_rate_limit(
        http_core::RateLimitAction::WebsocketConnect,
        http_core::RateLimitSubject::Server(id),
        user.id,
        authorized,
    )?;
    access
        .require_all(&[
            domain_access::ServerPermission::WebsocketConnect,
            domain_access::ServerPermission::ControlConsole,
        ])
        .map_err(ApiError::from)?;
    let actor = crate::actor_for(&state, user.id, user.is_admin, user.token_id)
        .await?
        .with_server_access(access);
    if server.kind() != ServerKind::Vm {
        return Err(DomainError::validation(
            "kind",
            "a VNC session is only available for virtual machines",
        )
        .into());
    }
    if server.status() != ServerStatus::Running {
        return Err(DomainError::conflict("the virtual machine is not running").into());
    }
    let Ok(upgrade) = upgrade else {
        // A plain request asks for the direct ticket handoff.
        if let Some(ticket) = state
            .servers
            .console_ticket_handoff(&server, true)
            .await
            .map_err(ApiError::from)?
        {
            return Ok(Json(DataPortTicketView::from(ticket)).into_response());
        }
        return Err(ApiError::bad_request("expected a websocket upgrade"));
    };
    // An upgrading browser chose the panel relay itself: the frontend only
    // opens this socket after the direct data URL failed or was refused.
    if state
        .servers
        .refuses_relay(&server)
        .await
        .map_err(ApiError::from)?
    {
        return Err(DomainError::unavailable(
            "the node's relay policy never relays through the panel",
        )
        .into());
    }
    Ok(upgrade.on_upgrade(move |socket| bridge_vnc(socket, state, server, actor)))
}

async fn bridge_vnc(
    socket: WebSocket,
    state: AppState,
    server: domain_servers::Server,
    actor: ServiceActor,
) {
    let mut browser = socket;
    let Ok(session) = state.servers.open_vnc_session(actor, server.id()).await else {
        let _ = browser.close().await;
        return;
    };

    let path = session.websocket_path.as_deref().unwrap_or("/");
    let target = format!("ws://{}:{}{path}", session.host, session.port);
    let Ok((node, _response)) = tokio_tungstenite::connect_async(&target).await else {
        let _ = browser.close().await;
        return;
    };

    let (mut browser_sink, mut browser_stream) = browser.split();
    let (mut node_sink, mut node_stream) = node.split();

    let browser_to_node = async {
        while let Some(message) = browser_stream.next().await {
            let forward = match message {
                Ok(Message::Binary(bytes)) => {
                    tokio_tungstenite::tungstenite::Message::Binary(bytes)
                }
                Ok(Message::Text(text)) => {
                    tokio_tungstenite::tungstenite::Message::Text(text.as_str().into())
                }
                Ok(Message::Ping(bytes)) => tokio_tungstenite::tungstenite::Message::Ping(bytes),
                Ok(Message::Pong(bytes)) => tokio_tungstenite::tungstenite::Message::Pong(bytes),
                Ok(Message::Close(_)) | Err(_) => break,
            };
            if node_sink.send(forward).await.is_err() {
                break;
            }
        }
    };

    let node_to_browser = async {
        while let Some(message) = node_stream.next().await {
            let forward = match message {
                Ok(tokio_tungstenite::tungstenite::Message::Binary(bytes)) => {
                    Message::Binary(bytes)
                }
                Ok(tokio_tungstenite::tungstenite::Message::Text(text)) => {
                    Message::Text(text.as_str().into())
                }
                Ok(tokio_tungstenite::tungstenite::Message::Ping(bytes)) => Message::Ping(bytes),
                Ok(tokio_tungstenite::tungstenite::Message::Pong(bytes)) => Message::Pong(bytes),
                Ok(
                    tokio_tungstenite::tungstenite::Message::Close(_)
                    | tokio_tungstenite::tungstenite::Message::Frame(_),
                )
                | Err(_) => break,
            };
            if browser_sink.send(forward).await.is_err() {
                break;
            }
        }
    };

    tokio::join!(browser_to_node, node_to_browser);
    let _ = browser_sink.close().await;
}

/// Build the console subresource router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/servers/{id}/vnc/keymap",
            route_get(get_keymap).put(set_keymap),
        )
        .route("/api/v1/servers/{id}/vnc/password", route_put(set_password))
        .route(
            "/api/v1/servers/{id}/vnc/sessions",
            route_post(open_session),
        )
        .route("/api/v1/servers/{id}/vnc", route_get(vnc_proxy))
        .route(
            "/api/v1/servers/{id}/console-sessions",
            route_get(list_sessions),
        )
}
