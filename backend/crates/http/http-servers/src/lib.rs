//! `/servers`: CRUD, power actions, the stats stream and the console.

use std::sync::Arc;

use app_servers::service::{Actor, NewServer};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get as route_get, post};
use axum::{Json, Router};
use domain_nodes::gateway::ConsoleFrame;
use domain_organizations::MemberRole;
use domain_servers::{
    PowerAction, PowerActionRecord, PowerActionStatus, Server, ServerKind, ServerOwner, ServerSpec,
};
use futures::{SinkExt, StreamExt};
use http_core::{ApiError, AppState, CurrentUser, Page, PageQuery};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What a user posts to create a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateServer {
    /// The node to place it on.
    pub node_id: String,
    /// The operator-facing name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image to create it from.
    pub image: String,
}

/// What an owner changes about a server.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateServer {
    /// A new name.
    pub name: Option<String>,
}

/// What a caller posts to hand a server to a new owner.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransferServer {
    /// `user` or `organization`.
    pub owner_type: String,
    /// The id of the new owner.
    pub owner_id: String,
}

/// What a user posts to request power.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PowerRequest {
    /// `start`, `stop`, `restart` or `kill`.
    pub action: String,
}

/// One server as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerView {
    /// The server id.
    pub id: String,
    /// The owning account or organization.
    pub owner_id: String,
    /// `user` or `organization`.
    pub owner_type: String,
    /// The owning organization, when the server is organization-owned.
    pub organization_id: Option<String>,
    /// The node hosting it.
    pub node_id: String,
    /// The operator-facing name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// The provisioning status.
    pub status: String,
    /// Why it failed, when it did.
    pub error_reason: Option<String>,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image it was created from.
    pub image: String,
}

/// One entry of a server's power history.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PowerActionView {
    /// `start`, `stop`, `restart` or `kill`.
    pub action: String,
    /// `requested`, `completed` or `failed`.
    pub status: String,
    /// The account that asked.
    pub requested_by: String,
    /// Why it failed, when it did.
    pub error: Option<String>,
}

/// One stats reading on the wire.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StatsMessage {
    /// CPU in use, as hundredths of one core.
    pub cpu_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Memory the instance may use, in megabytes.
    pub memory_limit_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
}

/// `GET /servers`: the servers the caller may see.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/servers",
    operation_id = "listServers",
    responses((status = 200, body = http_core::PageOf<ServerView>), (status = 401, description = "no session"), (status = 401, description = "refused"))
)]
pub async fn list(
    user: CurrentUser,
    State(state): State<AppState>,
    query: Query<ListQuery>,
) -> Result<Json<Page<ServerView>>, ApiError> {
    let actor = actor(&state, user).await?;
    let servers = state.servers.list(actor).await.map_err(ApiError::from)?;

    let owned: Vec<Server> = match query.owner_id.as_deref() {
        Some(text) => {
            let owner: UserId = text
                .parse()
                .map_err(|_| ApiError::bad_request("malformed owner id"))?;

            servers
                .into_iter()
                .filter(|server| server.owner() == ServerOwner::User(owner))
                .collect()
        }
        None => servers,
    };

    Ok(Json(query.page.paginate(owned.iter().map(view).collect())))
}

/// `GET /api/v1/admin/servers`: every server, for administration.
///
/// # Errors
///
/// Returns `403` without `server list` and propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/admin/servers",
    operation_id = "adminListServers",
    params(
        ("owner_id" = Option<String>, Query, description = "Only this user's servers"),
        ("organization_id" = Option<String>, Query, description = "Only this organization's servers")
    ),
    responses((status = 200, body = http_core::PageOf<ServerView>), (status = 403, description = "refused"))
)]
pub async fn admin_list(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    query: Query<AdminListQuery>,
) -> Result<Json<Page<ServerView>>, ApiError> {
    request_actor.require(domain_access::Permission::ServerList)?;
    let owner = match query.owner_id.as_deref() {
        Some(text) => Some(
            text.parse::<UserId>()
                .map_err(|_| ApiError::bad_request("malformed owner id"))?,
        ),
        None => None,
    };
    let organization = match query.organization_id.as_deref() {
        Some(text) => Some(
            text.parse::<OrganizationId>()
                .map_err(|_| ApiError::bad_request("malformed organization id"))?,
        ),
        None => None,
    };
    let actor = Actor {
        user_id: request_actor.user_id,
        is_admin: request_actor.is_admin(),
        organizations: memberships(&state, request_actor.user_id).await?,
        allowed_nodes: state
            .access
            .allowed_node_ids(request_actor.user_id)
            .await
            .map_err(ApiError::from)?,
    };
    let servers = state
        .servers
        .list_admin(actor, owner, organization)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(
        query.page.paginate(servers.iter().map(view).collect()),
    ))
}

/// The list filters of `GET /admin/servers`.
#[derive(Debug, Clone, Deserialize)]
pub struct AdminListQuery {
    /// Only this user's servers.
    pub owner_id: Option<String>,
    /// Only this organization's servers.
    pub organization_id: Option<String>,
    /// The page to read.
    #[serde(flatten)]
    pub page: PageQuery,
}

/// The list filters of `GET /servers`.
#[derive(Debug, Clone, Deserialize)]
pub struct ListQuery {
    /// Only this owner's servers, which only an administrator may narrow.
    pub owner_id: Option<String>,
    /// The page to read.
    #[serde(flatten)]
    pub page: PageQuery,
}

/// `POST /servers`: create a server and start provisioning.
///
/// # Errors
///
/// Returns `404` for an unknown node, `409` when the node is offline, and `422`
/// for a name or spec the domain rejects.
#[utoipa::path(
    post,
    path = "/api/v1/servers",
    operation_id = "createServer",
    request_body = CreateServer,
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<CreateServer>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let node_id: NodeId = request
        .node_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let kind = parse_kind(&request.kind)?;
    let spec = ServerSpec::builder()
        .cores(request.cores)
        .memory_mb(request.memory_mb)
        .disk_gb(request.disk_gb)
        .image(request.image)
        .build()
        .map_err(ApiError::from)?;

    let server = state
        .servers
        .create(
            actor(&state, user).await?,
            NewServer {
                node_id,
                name: request.name,
                kind,
                spec,
            },
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `GET /servers/{id}`: one server.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}",
    operation_id = "getServer",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let server = state
        .servers
        .get(actor(&state, user).await?, parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PATCH /servers/{id}`: rename a server.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `409` while it is being
/// worked on, and `422` for a blank name.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}",
    operation_id = "updateServer",
    request_body = UpdateServer,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn update(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateServer>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let mut server = state
        .servers
        .get(actor(&state, user).await?, id)
        .await
        .map_err(ApiError::from)?;

    if let Some(name) = changes.name {
        server.rename(name).map_err(ApiError::from)?;
        state
            .servers
            .servers()
            .update(&server)
            .await
            .map_err(ApiError::from)?;
    }

    Ok(Json(view(&server)))
}

/// `DELETE /servers/{id}`: request deletion.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see and `409` when it is
/// already being deleted.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}",
    operation_id = "removeServer",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn remove(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let id = parse_server(&id)?;
    let actor = actor(&state, user).await?;
    state
        .servers
        .delete(actor.clone(), id)
        .await
        .map_err(ApiError::from)?;

    let server = state.servers.get(actor, id).await.map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `POST /servers/{id}/power-actions`: request a power action.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `409` when the current
/// state does not allow the action, and `422` for an action outside the set.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/power-actions",
    operation_id = "requestPower",
    request_body = PowerRequest,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 202, body = PowerActionView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn power(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<PowerRequest>,
) -> Result<(StatusCode, Json<PowerActionView>), ApiError> {
    let action = parse_action(&request.action)?;
    let record = state
        .servers
        .power(actor(&state, user).await?, parse_server(&id)?, action)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(power_view(&record))))
}

/// `GET /servers/{id}/power-actions`: the history.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/power-actions",
    operation_id = "listPowerActions",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = Vec<PowerActionView>), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn power_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<PowerActionView>>, ApiError> {
    let records = state
        .servers
        .power_history(actor(&state, user).await?, parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(records.iter().map(power_view).collect()))
}

/// `GET /servers/{id}/stats/stream`: stats over WebSocket.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, and `400` for a request
/// that is not a WebSocket upgrade.
pub async fn stats_stream(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let server = state
        .servers
        .get(actor(&state, user).await?, parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;

    Ok(upgrade.on_upgrade(move |socket| stream_stats(socket, state, server)))
}

async fn stream_stats(mut socket: WebSocket, state: AppState, server: Server) {
    let Some(provider_id) = server.provider_id().map(std::borrow::ToOwned::to_owned) else {
        // A server the node does not know yet has nothing to report; closing is
        // the honest answer, and the client reconnects once it is provisioned.
        let _ = socket.close().await;
        return;
    };

    loop {
        let reading = state
            .servers
            .gateway()
            .instance_stats(server.node_id(), &provider_id)
            .await;

        let message = match reading {
            Ok(reading) => StatsMessage {
                cpu_centi: reading.cpu_centi,
                memory_used_mb: reading.memory_used_mb,
                memory_limit_mb: reading.memory_limit_mb,
                disk_used_gb: reading.disk_used_gb,
            },
            Err(error) => {
                let _ = socket.close().await;
                tracing::debug!(%error, "closing a stats stream");

                return;
            }
        };

        let Ok(payload) = serde_json::to_string(&message) else {
            return;
        };

        if socket.send(Message::Text(payload.into())).await.is_err() {
            return;
        }

        // One reading per tick, so the browser chart gets a steady cadence
        // instead of a burst whenever the node answers quickly.
        tokio::time::sleep(state.stats_interval).await;
    }
}

/// `GET /servers/{id}/console`: the console over WebSocket.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, and `400` for a request
/// that is not a WebSocket upgrade.
pub async fn console(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let server = state
        .servers
        .get(actor(&state, user).await?, parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;

    Ok(upgrade.on_upgrade(move |socket| bridge_console(socket, state, server)))
}

async fn bridge_console(socket: WebSocket, state: AppState, server: Server) {
    let mut socket = socket;
    let Some(provider_id) = server.provider_id().map(std::borrow::ToOwned::to_owned) else {
        let _ = socket.close().await;
        return;
    };

    let (mut sink, mut stream) = socket.split();
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel::<ConsoleFrame>();
    let (output_tx, mut output_rx) = tokio::sync::mpsc::unbounded_channel::<ConsoleFrame>();

    let gateway = Arc::clone(&state.servers);
    let gateway = gateway.gateway();
    let node = server.node_id();
    let pump = tokio::spawn(async move {
        gateway
            .open_console(node, &provider_id, input_rx, output_tx)
            .await
    });

    let writer = tokio::spawn(async move {
        while let Some(frame) = output_rx.recv().await {
            let ConsoleFrame::Output(bytes) = frame else {
                continue;
            };

            if sink.send(Message::Binary(bytes.into())).await.is_err() {
                return;
            }
        }
    });

    while let Some(message) = stream.next().await {
        let frame = match message {
            Ok(Message::Binary(bytes)) => ConsoleFrame::Input(bytes.to_vec()),
            Ok(Message::Text(text)) => ConsoleFrame::Input(text.as_bytes().to_vec()),
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
        };

        if input_tx.send(frame).is_err() {
            break;
        }
    }

    drop(input_tx);
    let _ = pump.await;
    writer.abort();
}

/// `POST /servers/{id}/transfers`: hand a server to a new owner.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `403` when the caller
/// may not transfer it or hand it to the target, `409` while it is being
/// deleted, and `422` for an unknown owner type.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/transfers",
    operation_id = "transferServer",
    request_body = TransferServer,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "refused"))
)]
pub async fn transfer(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<TransferServer>,
) -> Result<Json<ServerView>, ApiError> {
    let new_owner = parse_owner(&request.owner_type, &request.owner_id)?;
    let server = state
        .servers
        .transfer(actor(&state, user).await?, parse_server(&id)?, new_owner)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// The acting user's organization memberships, with their roles.
async fn memberships(
    state: &AppState,
    user_id: UserId,
) -> Result<Vec<(OrganizationId, MemberRole)>, ApiError> {
    let memberships = state
        .organizations
        .memberships_of_user(user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(memberships
        .into_iter()
        .map(|membership| (membership.organization_id(), membership.role()))
        .collect())
}

async fn actor(state: &AppState, user: CurrentUser) -> Result<Actor, ApiError> {
    Ok(Actor {
        user_id: user.id,
        is_admin: user.is_admin,
        organizations: memberships(state, user.id).await?,
        allowed_nodes: state
            .access
            .allowed_node_ids(user.id)
            .await
            .map_err(ApiError::from)?,
    })
}

fn parse_owner(owner_type: &str, owner_id: &str) -> Result<ServerOwner, ApiError> {
    match owner_type {
        "user" => owner_id
            .parse()
            .map(ServerOwner::User)
            .map_err(|_| ApiError::bad_request("malformed owner id")),
        "organization" => owner_id
            .parse()
            .map(ServerOwner::Organization)
            .map_err(|_| ApiError::bad_request("malformed organization id")),
        other => Err(DomainError::validation(
            "owner_type",
            format!("unknown owner type `{other}`"),
        )
        .into()),
    }
}

fn view(server: &Server) -> ServerView {
    let spec = server.spec();
    let (owner_type, organization_id) = match server.owner() {
        ServerOwner::User(_) => ("user".to_owned(), None),
        ServerOwner::Organization(id) => ("organization".to_owned(), Some(id.to_string())),
    };

    ServerView {
        id: server.id().to_string(),
        owner_id: server.owner().id_text(),
        owner_type,
        organization_id,
        node_id: server.node_id().to_string(),
        name: server.name().to_string(),
        kind: server.kind().as_str().to_owned(),
        status: server.status().as_str().to_owned(),
        error_reason: server.error_reason().map(std::borrow::ToOwned::to_owned),
        cores: spec.cores(),
        memory_mb: spec.memory_mb(),
        disk_gb: spec.disk_gb(),
        image: spec.image().to_string(),
    }
}

fn power_view(record: &PowerActionRecord) -> PowerActionView {
    PowerActionView {
        action: record.action().as_str().to_owned(),
        status: power_status(record.status()),
        requested_by: record.requested_by().to_string(),
        error: record.error().map(std::borrow::ToOwned::to_owned),
    }
}

/// The wire form of a power-action outcome.
fn power_status(status: PowerActionStatus) -> String {
    match status {
        PowerActionStatus::Requested => "requested",
        PowerActionStatus::Completed => "completed",
        PowerActionStatus::Failed => "failed",
    }
    .to_owned()
}

fn parse_server(text: &str) -> Result<ServerId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_kind(text: &str) -> Result<ServerKind, ApiError> {
    match text {
        "vm" => Ok(ServerKind::Vm),
        "container" => Ok(ServerKind::Container),
        "game" => Ok(ServerKind::Game),
        other => Err(DomainError::validation("kind", format!("unknown kind `{other}`")).into()),
    }
}

fn parse_action(text: &str) -> Result<PowerAction, ApiError> {
    match text {
        "start" => Ok(PowerAction::Start),
        "stop" => Ok(PowerAction::Stop),
        "restart" => Ok(PowerAction::Restart),
        "kill" => Ok(PowerAction::Kill),
        other => Err(DomainError::validation("action", format!("unknown action `{other}`")).into()),
    }
}

/// Build the server router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/servers", route_get(list).post(create))
        .route(
            "/api/v1/servers/{id}",
            route_get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/servers/{id}/power-actions",
            route_get(power_history).post(power),
        )
        .route("/api/v1/servers/{id}/transfers", post(transfer))
        .route("/api/v1/servers/{id}/stats/stream", route_get(stats_stream))
        .route("/api/v1/servers/{id}/console", route_get(console))
        .route("/api/v1/admin/servers", route_get(admin_list))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            admin_list,
            create,
            get,
            update,
            remove,
            power,
            power_history,
            transfer
        ),
        components(schemas(
            ServerView,
            CreateServer,
            UpdateServer,
            TransferServer,
            PowerRequest,
            PowerActionView,
            StatsMessage
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
