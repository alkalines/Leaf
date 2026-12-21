//! `/servers/{id}` console subresources: VNC keymap, VNC password, opening a
//! VNC session, the console session history, and the VNC websocket proxy.

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_servers::ConsoleSession;
use http_core::{
    ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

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

/// One VNC session as the browser attaches to it directly on the node.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VncSessionView {
    /// The node's authenticated VNC endpoint.
    pub endpoint: String,
    /// The short-lived single-use capability the browser presents to the node.
    pub capability: String,
    /// When the capability expires.
    pub expires_at: String,
    /// The keymap the session uses.
    pub keymap: String,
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
/// `422` when the server is not a VM or the node does not serve VNC, and `503`
/// when no node tunnel is wired.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/vnc/sessions",
    operation_id = "openServerVncSession",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = VncSessionView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "unsupported"), (status = 503, description = "node tunnel unavailable"))
)]
pub async fn open_session(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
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
    let origin = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let session = state
        .servers
        .open_vnc_session(actor, id, origin)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(VncSessionView {
        endpoint: session.endpoint().to_owned(),
        capability: session.capability().to_owned(),
        expires_at: session.expires_at().to_string(),
        keymap: session.keymap().to_owned(),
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
        .route(
            "/api/v1/servers/{id}/console-sessions",
            route_get(list_sessions),
        )
}
