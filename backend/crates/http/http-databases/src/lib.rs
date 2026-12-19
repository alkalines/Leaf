//! `/database-hosts` and `/servers/{id}/databases`: database host
//! administration and server database provisioning, listing, password
//! rotation, and deletion.

use std::str::FromStr;

use app_databases::{
    DatabaseWithPassword, HostSummary, NewDatabaseHost, NewServerDatabase, UpdateDatabaseHost,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post};
use axum::{Json, Router};
use domain_access::{Permission, ServerPermission};
use domain_databases::{DatabaseHostId, ServerDatabaseId};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One database host as the API renders it. The administrator password is
/// never returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DatabaseHostView {
    /// The host id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The host name or address.
    pub hostname: String,
    /// The TCP port.
    pub port: u16,
    /// The administrator user name.
    pub username: String,
    /// The maximum database count; zero means unlimited.
    pub max_databases: u32,
    /// How many databases live on the host.
    pub database_count: u32,
    /// Whether the host reached its maximum database count.
    pub full: bool,
    /// The associated node ids.
    pub nodes: Vec<String>,
    /// Whether administrator credentials are stored.
    pub has_credentials: bool,
}

/// What an administrator posts to register a database host.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateDatabaseHost {
    /// The display name.
    pub name: String,
    /// The host name or address.
    pub hostname: String,
    /// The TCP port.
    pub port: u16,
    /// The administrator user name.
    pub username: String,
    /// The plaintext administrator password, encrypted before storage.
    pub password: String,
    /// The maximum database count; zero means unlimited.
    #[serde(default)]
    pub max_databases: u32,
    /// The nodes associated with the host; empty makes it global.
    #[serde(default)]
    pub nodes: Vec<String>,
}

/// What an administrator sends to change a database host.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateDatabaseHostRequest {
    /// A new display name.
    pub name: Option<String>,
    /// A new host name or address.
    pub hostname: Option<String>,
    /// A new TCP port.
    pub port: Option<u16>,
    /// A new administrator user name.
    pub username: Option<String>,
    /// A new plaintext password; absent keeps the stored one.
    pub password: Option<String>,
    /// A new maximum database count.
    pub max_databases: Option<u32>,
    /// Replacement node associations.
    pub nodes: Option<Vec<String>>,
}

/// One server database as the API renders it. The password field is omitted
/// when the caller lacks the view-password permission.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerDatabaseView {
    /// The database id.
    pub id: String,
    /// The host it lives on.
    pub host_id: String,
    /// The prefixed database name.
    pub name: String,
    /// The prefixed user name.
    pub username: String,
    /// The remote access pattern.
    pub remote: String,
    /// The connection limit, when set.
    pub max_connections: Option<u32>,
    /// The plaintext password, when revealed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}
/// The filters, sort, and page of server database lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DatabaseListQuery {
    /// Only databases whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only databases whose remote pattern contains this text, ignoring case.
    pub remote: Option<String>,
    /// Sort key: `name`, `username`, `host_id`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the database label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of database host lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DatabaseHostListQuery {
    /// Only hosts whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only hosts whose hostname contains this text, ignoring case.
    pub hostname: Option<String>,
    /// Sort key: `name`, `hostname`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the host label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// What a caller posts to create a server database.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateServerDatabase {
    /// The host to provision on; absent selects a linked host.
    #[serde(default)]
    pub host: Option<String>,
    /// The user-supplied name, without the server prefix; absent generates one
    /// when random host selection is enabled.
    #[serde(default)]
    pub name: Option<String>,
    /// The remote access pattern.
    #[serde(default = "default_remote")]
    pub remote: String,
    /// The connection limit, when set.
    #[serde(default)]
    pub max_connections: Option<u32>,
}

/// A server database backup archive as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerDatabaseBackupView {
    /// The database that was dumped.
    pub database_id: String,
    /// Where the archive was written.
    pub location: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
}

fn default_remote() -> String {
    "%".to_owned()
}

/// `GET /database-hosts`: the database hosts the administrator may see.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/database-hosts",
    operation_id = "listDatabaseHosts",
    params(DatabaseHostListQuery),
    responses((status = 200, body = http_core::PageOf<DatabaseHostView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_database_hosts(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<DatabaseHostListQuery>,
) -> Result<Json<Page<DatabaseHostView>>, ApiError> {
    actor.require(Permission::DatabaseList)?;
    let name = text_filter(query.name.as_deref());
    let hostname = text_filter(query.hostname.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "hostname", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let allowed = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let hosts = state
        .databases
        .list_hosts(allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<DatabaseHostView> = hosts
        .iter()
        .map(host_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.hostname, hostname.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "hostname" => view.hostname.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.hostname)
    })))
}

/// `GET /database-hosts/{id}`: one database host.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an invisible host.
#[utoipa::path(
    get,
    path = "/api/v1/database-hosts/{id}",
    operation_id = "getDatabaseHost",
    params(("id" = String, description = "The database host id")),
    responses((status = 200, body = DatabaseHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_database_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DatabaseHostView>, ApiError> {
    actor.require(Permission::DatabaseView)?;
    let id: DatabaseHostId = id.parse().map_err(ApiError::from)?;
    let allowed = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let summary = state
        .databases
        .host(id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(host_view(&summary)))
}

/// `POST /database-hosts`: register a database host.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `422` for invalid fields, and `403`
/// when a restricted administrator names an inaccessible node.
#[utoipa::path(
    post,
    path = "/api/v1/database-hosts",
    operation_id = "createDatabaseHost",
    request_body = CreateDatabaseHost,
    responses((status = 201, body = DatabaseHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_database_host(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateDatabaseHost>,
) -> Result<(StatusCode, Json<DatabaseHostView>), ApiError> {
    actor.require(Permission::DatabaseCreate)?;
    let allowed = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let nodes = parse_nodes(&request.nodes)?;
    let summary = state
        .databases
        .create_host(
            actor.user_id,
            actor.token_id,
            NewDatabaseHost {
                name: request.name,
                hostname: request.hostname,
                port: request.port,
                username: request.username,
                password: request.password,
                max_databases: request.max_databases,
                nodes,
            },
            allowed.as_ref(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(host_view(&summary))))
}

/// `PATCH /database-hosts/{id}`: change a database host.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible host, and
/// `422` for invalid fields.
#[utoipa::path(
    patch,
    path = "/api/v1/database-hosts/{id}",
    operation_id = "updateDatabaseHost",
    params(("id" = String, description = "The database host id")),
    request_body = UpdateDatabaseHostRequest,
    responses((status = 200, body = DatabaseHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_database_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateDatabaseHostRequest>,
) -> Result<Json<DatabaseHostView>, ApiError> {
    actor.require(Permission::DatabaseUpdate)?;
    let id: DatabaseHostId = id.parse().map_err(ApiError::from)?;
    let allowed = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let nodes = request.nodes.as_deref().map(parse_nodes).transpose()?;
    let summary = state
        .databases
        .update_host(
            actor.user_id,
            actor.token_id,
            id,
            UpdateDatabaseHost {
                name: request.name,
                hostname: request.hostname,
                port: request.port,
                username: request.username,
                password: request.password,
                max_databases: request.max_databases,
                nodes,
            },
            allowed.as_ref(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(host_view(&summary)))
}

/// `DELETE /database-hosts/{id}`: remove a database host.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible host, and
/// `409` when databases still live on it.
#[utoipa::path(
    delete,
    path = "/api/v1/database-hosts/{id}",
    operation_id = "deleteDatabaseHost",
    params(("id" = String, description = "The database host id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_database_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::DatabaseDelete)?;
    let id: DatabaseHostId = id.parse().map_err(ApiError::from)?;
    let allowed = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    state
        .databases
        .delete_host(actor.user_id, actor.token_id, id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /servers/{id}/databases`: a server's databases, with passwords only
/// when the caller holds the view-password permission.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without database read.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/databases",
    operation_id = "listServerDatabases",
    params(("id" = String, description = "The server id"), DatabaseListQuery),
    responses((status = 200, body = http_core::PageOf<ServerDatabaseView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list_server_databases(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<DatabaseListQuery>,
) -> Result<Json<Page<ServerDatabaseView>>, ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    access
        .require(ServerPermission::DatabaseRead)
        .map_err(ApiError::from)?;
    let reveal = access.allows(ServerPermission::DatabaseViewPassword);
    let name = text_filter(query.name.as_deref());
    let remote = text_filter(query.remote.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "username", "host_id", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let databases = state
        .databases
        .list_databases(server, reveal)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ServerDatabaseView> = databases
        .iter()
        .map(database_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.remote, remote.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "username" => view.username.clone(),
        "host_id" => view.host_id.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.username)
    })))
}

/// `POST /servers/{id}/databases`: provision a database on a linked host.
///
/// # Errors
///
/// Returns `403` without database create or when the client database feature
/// is disabled, `404` for an invisible server, `409` for a limit or missing
/// host, `422` for an invalid name or remote, and `429` when the server
/// exceeds its database creation allowance.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/databases",
    operation_id = "createServerDatabase",
    params(("id" = String, description = "The server id")),
    request_body = CreateServerDatabase,
    responses((status = 201, body = ServerDatabaseView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"), (status = 429, description = "rate limited"))
)]
pub async fn create_server_database(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateServerDatabase>,
) -> Result<(StatusCode, Json<ServerDatabaseView>), ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    let authorized = access.allows(ServerPermission::DatabaseCreate);
    state.check_rate_limit(
        http_core::RateLimitAction::DatabaseCreate,
        http_core::RateLimitSubject::Server(server),
        user.id,
        authorized,
    )?;
    access
        .require(ServerPermission::DatabaseCreate)
        .map_err(ApiError::from)?;
    let features = state.effective_features();
    features.require_databases().map_err(ApiError::from)?;
    let host_id = request
        .host
        .as_deref()
        .map(DatabaseHostId::from_str)
        .transpose()
        .map_err(ApiError::from)?;
    let created = state
        .databases
        .create_database(
            user.id,
            user.token_id,
            server,
            NewServerDatabase {
                host_id,
                name: request.name,
                remote: request.remote,
                max_connections: request.max_connections,
            },
            features.databases_allow_random(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(database_view(&created))))
}

/// `POST /servers/{id}/databases/{database_id}/rotate-password`: rotate a
/// database password and return the new one.
///
/// # Errors
///
/// Returns `403` without database update, `404` for an invisible server or
/// database, and `503` when the host refuses the rotation.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/databases/{database_id}/rotate-password",
    operation_id = "rotateServerDatabasePassword",
    params(
        ("id" = String, description = "The server id"),
        ("database_id" = String, description = "The database id")
    ),
    responses((status = 200, body = ServerDatabaseView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 503, description = "host refused"))
)]
pub async fn rotate_server_database_password(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, database_id)): Path<(String, String)>,
) -> Result<Json<ServerDatabaseView>, ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    access
        .require(ServerPermission::DatabaseUpdate)
        .map_err(ApiError::from)?;
    let database_id: ServerDatabaseId = database_id.parse().map_err(ApiError::from)?;
    let rotated = state
        .databases
        .rotate_password(user.id, user.token_id, server, database_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(database_view(&rotated)))
}

/// `POST /servers/{id}/databases/{database_id}/backup`: dump a server
/// database into an archive.
///
/// # Errors
///
/// Returns `403` without database read, `404` for an invisible server or
/// database, and `503` when the host refuses the dump.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/databases/{database_id}/backup",
    operation_id = "backupServerDatabase",
    params(
        ("id" = String, description = "The server id"),
        ("database_id" = String, description = "The database id")
    ),
    responses((status = 200, body = ServerDatabaseBackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 503, description = "host refused"))
)]
pub async fn backup_server_database(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, database_id)): Path<(String, String)>,
) -> Result<Json<ServerDatabaseBackupView>, ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    access
        .require(ServerPermission::DatabaseRead)
        .map_err(ApiError::from)?;
    let database_id: ServerDatabaseId = database_id.parse().map_err(ApiError::from)?;
    let backup = state
        .databases
        .backup_database(user.id, user.token_id, server, database_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ServerDatabaseBackupView {
        database_id: backup.database_id.to_string(),
        location: backup.location,
        size_bytes: backup.size_bytes,
    }))
}

/// `DELETE /servers/{id}/databases/{database_id}`: delete a database and its
/// user.
///
/// # Errors
///
/// Returns `403` without database delete, `404` for an invisible server or
/// database, and `503` when the host refuses the drop.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/databases/{database_id}",
    operation_id = "deleteServerDatabase",
    params(
        ("id" = String, description = "The server id"),
        ("database_id" = String, description = "The database id")
    ),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 503, description = "host refused"))
)]
pub async fn delete_server_database(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, database_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    access
        .require(ServerPermission::DatabaseDelete)
        .map_err(ApiError::from)?;
    let database_id: ServerDatabaseId = database_id.parse().map_err(ApiError::from)?;
    state
        .databases
        .delete_database(user.id, user.token_id, server, database_id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

fn parse_server(id: &str) -> Result<ServerId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_nodes(nodes: &[String]) -> Result<Vec<NodeId>, ApiError> {
    nodes
        .iter()
        .map(|text| {
            text.parse::<NodeId>()
                .map_err(|_| ApiError::bad_request("malformed node id"))
        })
        .collect()
}

fn host_view(summary: &HostSummary) -> DatabaseHostView {
    DatabaseHostView {
        id: summary.host.id().to_string(),
        name: summary.host.name().to_owned(),
        hostname: summary.host.hostname().to_owned(),
        port: summary.host.port(),
        username: summary.host.admin_username().to_owned(),
        max_databases: summary.host.max_databases(),
        database_count: summary.database_count,
        full: summary.full,
        nodes: summary
            .host
            .nodes()
            .iter()
            .map(ToString::to_string)
            .collect(),
        has_credentials: summary.host.has_credentials(),
    }
}

fn database_view(entry: &DatabaseWithPassword) -> ServerDatabaseView {
    ServerDatabaseView {
        id: entry.database.id().to_string(),
        host_id: entry.database.host_id().to_string(),
        name: entry.database.name().to_owned(),
        username: entry.database.username().to_owned(),
        remote: entry.database.remote().to_owned(),
        max_connections: entry.database.max_connections(),
        password: entry.password.clone(),
    }
}

/// Build the databases router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/database-hosts",
            route_get(list_database_hosts).post(create_database_host),
        )
        .route(
            "/api/v1/database-hosts/{id}",
            route_get(get_database_host)
                .patch(update_database_host)
                .delete(delete_database_host),
        )
        .route(
            "/api/v1/servers/{id}/databases",
            route_get(list_server_databases).post(create_server_database),
        )
        .route(
            "/api/v1/servers/{id}/databases/{database_id}/rotate-password",
            post(rotate_server_database_password),
        )
        .route(
            "/api/v1/servers/{id}/databases/{database_id}/backup",
            post(backup_server_database),
        )
        .route(
            "/api/v1/servers/{id}/databases/{database_id}",
            axum::routing::delete(delete_server_database),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_database_hosts,
            get_database_host,
            create_database_host,
            update_database_host,
            delete_database_host,
            list_server_databases,
            create_server_database,
            rotate_server_database_password,
            backup_server_database,
            delete_server_database
        ),
        components(schemas(
            DatabaseHostView,
            CreateDatabaseHost,
            UpdateDatabaseHostRequest,
            ServerDatabaseView,
            CreateServerDatabase,
            ServerDatabaseBackupView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
