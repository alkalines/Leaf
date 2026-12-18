//! `/servers/{id}` lifecycle subresources: rebuild, clone, rescue, lock,
//! hostname, root password, notes, tags, configuration, resize, plan upgrade,
//! migration, self-shutdown, and suspension.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{post as route_post, put as route_put};
use axum::{Json, Router};
use domain_servers::advanced::{
    AdvancedConfig, BootDevice, CpuMode, DiskCacheMode, IoMode, NumaConfig, OvercommitRatio,
};
use domain_servers::{SelfShutdown, Server, ServerSpec};
use http_core::{ApiError, AppState, CurrentUser};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{ServerView, parse_server, validate_iso, view};

/// What a caller posts to rebuild a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RebuildRequest {
    /// The OS template name.
    pub template: String,
    /// The new root password.
    pub root_password: String,
    /// The optional new hostname.
    pub hostname: Option<String>,
}

/// What a caller posts to clone a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CloneRequest {
    /// The new server's name.
    pub name: String,
    /// Whether to copy the disks.
    #[serde(default = "default_true")]
    pub include_disks: bool,
    /// An optional destination node.
    pub target_node: Option<String>,
}

const fn default_true() -> bool {
    true
}

/// What a caller posts to enable rescue mode.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RescueRequest {
    /// The rescue password.
    pub password: String,
}

/// What an administrator posts to lock or unlock a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LockRequest {
    /// Whether the server is locked.
    pub locked: bool,
}

/// What a caller posts to change the hostname.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct HostnameRequest {
    /// The new hostname.
    pub hostname: String,
}

/// What a caller posts to change the root password.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RootPasswordRequest {
    /// The new root password.
    pub root_password: String,
}

/// What a caller posts to change notes and tags.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NotesTagsRequest {
    /// The notes text.
    pub notes: Option<String>,
    /// The full tag list.
    pub tags: Option<Vec<String>>,
}

/// What an administrator posts to change advanced VM configuration.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct AdvancedRequest {
    /// Boot order, first device first.
    pub boot_order: Option<Vec<String>>,
    /// CPU mode: `host-passthrough`, `host-model`, or a custom model.
    pub cpu_mode: Option<String>,
    /// CPU topology: sockets, cores per socket, threads per core.
    pub cpu_topology: Option<[u16; 3]>,
    /// Host core indices to pin to.
    pub cpu_pinning: Option<Vec<u16>>,
    /// Enable NUMA.
    pub numa: Option<bool>,
    /// NUMA node placement.
    pub numa_node: Option<u8>,
    /// Disk cache mode.
    pub disk_cache: Option<String>,
    /// I/O mode: `threads` or `native`.
    pub io_mode: Option<String>,
    /// Disk IOPS limit.
    pub iops_limit: Option<u32>,
    /// Disk bandwidth limit in Mbps.
    pub disk_bandwidth_limit_mbps: Option<u32>,
    /// Memory overcommit multiplier.
    pub memory_overcommit: Option<f64>,
    /// Enable MAC anti-spoofing.
    pub mac_anti_spoofing: Option<bool>,
}

/// What a caller posts to resize a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResizeRequest {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
}

/// What a caller posts to move a server to another plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PlanUpgradeRequest {
    /// The plan id.
    pub plan_id: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
}

/// What an administrator posts to migrate a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MigrateRequest {
    /// The destination node id.
    pub target_node: String,
    /// Whether the instance stays running.
    #[serde(default)]
    pub live: bool,
}

/// What an administrator posts to migrate a server's disk.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MigrateDiskRequest {
    /// The source pool.
    pub from_pool: String,
    /// The destination pool.
    pub to_pool: String,
    /// An optional target disk format.
    pub format: Option<String>,
}

/// What a caller posts to attach an ISO to a CD-ROM slot.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AttachIsoRequest {
    /// The ISO to attach.
    pub iso_id: String,
    /// The CD-ROM slot: `primary` or `secondary`.
    #[serde(default = "default_primary")]
    pub slot: String,
    /// Whether the server should boot from the CD-ROM first.
    #[serde(default)]
    pub boot: bool,
}

fn default_primary() -> String {
    "primary".to_owned()
}

/// What a caller posts to detach an ISO from a CD-ROM slot.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DetachIsoRequest {
    /// The CD-ROM slot: `primary` or `secondary`.
    #[serde(default = "default_primary")]
    pub slot: String,
}

/// Parse a CD-ROM slot name.
fn parse_slot(text: &str) -> Result<domain_servers::CdRomSlot, ApiError> {
    match text {
        "primary" => Ok(domain_servers::CdRomSlot::Primary),
        "secondary" => Ok(domain_servers::CdRomSlot::Secondary),
        other => {
            Err(DomainError::validation("slot", format!("unknown cd-rom slot `{other}`")).into())
        }
    }
}

/// What a caller posts to configure self-shutdown.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SelfShutdownRequest {
    /// The hour of the day in UTC, 0 to 23, or `null` to clear it.
    pub hour: Option<u8>,
    /// The minute of the hour, 0 to 59.
    pub minute: Option<u8>,
}

/// `POST /servers/{id}/rebuild`: reinstall the OS from a template.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when refused, and `422` for an
/// invalid template, password, or hostname.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/rebuild",
    operation_id = "rebuildServer",
    request_body = RebuildRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn rebuild(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RebuildRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[domain_access::ServerPermission::SettingsReinstall],
    )
    .await?;
    let server = state
        .servers
        .rebuild(
            actor,
            id,
            request.template,
            request.root_password,
            request.hostname,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `POST /servers/{id}/reinstall`: rerun a game server's install script.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when refused, and `422` for a
/// server that is not a game server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/reinstall",
    operation_id = "reinstallServer",
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn reinstall(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[domain_access::ServerPermission::SettingsReinstall],
    )
    .await?;
    let server = state
        .servers
        .reinstall(actor, id)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `POST /servers/{id}/clone`: clone the server into a new one.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when refused, and `422` for a
/// blank name.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/clone",
    operation_id = "cloneServer",
    request_body = CloneRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn clone(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CloneRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let target_node = match request.target_node {
        Some(text) => Some(
            text.parse::<NodeId>()
                .map_err(|_| ApiError::bad_request("malformed node id"))?,
        ),
        None => None,
    };
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let clone = app_servers::ServerService::clone(
        &state.servers,
        actor,
        id,
        request.name,
        request.include_disks,
        target_node,
    )
    .await
    .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&clone))))
}

/// `POST /servers/{id}/rescue`: enable rescue mode.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when refused, and `422` for a
/// blank password.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/rescue",
    operation_id = "enableRescue",
    request_body = RescueRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn rescue(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RescueRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .enable_rescue(actor, id, request.password)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `DELETE /servers/{id}/rescue`: disable rescue mode.
///
/// # Errors
///
/// Returns `404` for an invisible server and `409` when rescue is inactive.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/rescue",
    operation_id = "disableRescue",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn disable_rescue(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .disable_rescue(actor, id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PUT /servers/{id}/lock`: lock or unlock a server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an invisible server.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/lock",
    operation_id = "setServerLock",
    request_body = LockRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_lock(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<LockRequest>,
) -> Result<Json<ServerView>, ApiError> {
    request_actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = request_actor.is_admin();
    let (_, actor) = crate::actor_for_server(
        &state,
        request_actor.user_id,
        request_actor.permissions,
        is_admin,
        request_actor.access_token,
        id,
        &[],
    )
    .await?;
    let server = state
        .servers
        .set_lock(actor, id, request.locked)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PUT /servers/{id}/hostname`: change the hostname.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when locked, and `422` for an
/// invalid hostname.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/hostname",
    operation_id = "setServerHostname",
    request_body = HostnameRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn set_hostname(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<HostnameRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_hostname(actor, id, request.hostname)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PUT /servers/{id}/root-password`: change the root password.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when locked or stopped, and
/// `422` for a blank password.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/root-password",
    operation_id = "setServerRootPassword",
    request_body = RootPasswordRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn set_root_password(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RootPasswordRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_root_password(actor, id, request.root_password)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PUT /servers/{id}/notes`: change notes and tags.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for a blank tag.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/notes",
    operation_id = "setServerNotes",
    request_body = NotesTagsRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn set_notes(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<NotesTagsRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_notes_and_tags(actor, id, request.notes, request.tags)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `PUT /servers/{id}/configuration`: change advanced VM configuration.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible server, and
/// `422` for invalid values.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/configuration",
    operation_id = "setServerConfiguration",
    request_body = AdvancedRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_configuration(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AdvancedRequest>,
) -> Result<Json<ServerView>, ApiError> {
    request_actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = request_actor.is_admin();
    let (server, actor) = crate::actor_for_server(
        &state,
        request_actor.user_id,
        request_actor.permissions,
        is_admin,
        request_actor.access_token,
        id,
        &[],
    )
    .await?;
    let advanced = apply_advanced(&server, request)?;
    let server = state
        .servers
        .set_advanced(actor, server.id(), advanced)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/resize`: resize CPU, memory, and disk.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` when refused, and `422` for a
/// shrinking or non-positive value.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/resize",
    operation_id = "resizeServer",
    request_body = ResizeRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn resize(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ResizeRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let spec = ServerSpec::builder()
        .cores(request.cores)
        .memory_mb(request.memory_mb)
        .disk_gb(request.disk_gb)
        .image(server.spec().image().to_owned())
        .build()
        .map_err(ApiError::from)?;
    let server = state
        .servers
        .resize(actor, server.id(), spec)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `POST /servers/{id}/plan`: move the server to another plan.
///
/// # Errors
///
/// Returns `404` for an invisible server and `409` when the plan downgrades a
/// running server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/plan",
    operation_id = "upgradeServerPlan",
    request_body = PlanUpgradeRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn upgrade_plan(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<PlanUpgradeRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let plan_id = uuid::Uuid::parse_str(&request.plan_id)
        .map_err(|_| ApiError::bad_request("malformed plan id"))?;
    let spec = ServerSpec::builder()
        .cores(request.cores)
        .memory_mb(request.memory_mb)
        .disk_gb(request.disk_gb)
        .image(server.spec().image().to_owned())
        .build()
        .map_err(ApiError::from)?;
    let server = state
        .servers
        .upgrade_plan(actor, server.id(), plan_id, spec)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/migrate`: migrate the server to another node.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible server, and
/// `422` for an invalid destination.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/migrate",
    operation_id = "migrateServer",
    request_body = MigrateRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn migrate(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MigrateRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    request_actor.require(domain_access::Permission::ServerUpdate)?;
    let target: NodeId = request
        .target_node
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let id = parse_server(&id)?;
    let is_admin = request_actor.is_admin();
    let (_, actor) = crate::actor_for_server(
        &state,
        request_actor.user_id,
        request_actor.permissions,
        is_admin,
        request_actor.access_token,
        id,
        &[],
    )
    .await?;
    let server = state
        .servers
        .migrate(actor, id, target, request.live)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `POST /servers/{id}/migrate-disk`: migrate the server's disk to another pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible server, and
/// `422` for an unchanged pool.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/migrate-disk",
    operation_id = "migrateServerDisk",
    request_body = MigrateDiskRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn migrate_disk(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MigrateDiskRequest>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    request_actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = request_actor.is_admin();
    let (_, actor) = crate::actor_for_server(
        &state,
        request_actor.user_id,
        request_actor.permissions,
        is_admin,
        request_actor.access_token,
        id,
        &[],
    )
    .await?;
    let server = state
        .servers
        .migrate_disk(
            actor,
            id,
            request.from_pool,
            request.to_pool,
            request.format,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// `PUT /servers/{id}/self-shutdown`: configure self-shutdown.
///
/// # Errors
///
/// Returns `404` for an invisible server and `409` when locked.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/self-shutdown",
    operation_id = "setSelfShutdown",
    request_body = SelfShutdownRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn set_self_shutdown(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SelfShutdownRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let at = match (request.hour, request.minute) {
        (Some(hour), Some(minute)) => {
            Some(SelfShutdown::new(hour, minute).map_err(ApiError::from)?)
        }
        (None, None) => None,
        _ => {
            return Err(
                DomainError::validation("self_shutdown", "hour and minute go together").into(),
            );
        }
    };
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .set_self_shutdown(actor, id, at)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/suspend`: suspend a server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an invisible server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/suspend",
    operation_id = "suspendServer",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn suspend(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    request_actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = request_actor.is_admin();
    let (_, actor) = crate::actor_for_server(
        &state,
        request_actor.user_id,
        request_actor.permissions,
        is_admin,
        request_actor.access_token,
        id,
        &[],
    )
    .await?;
    let server = state
        .servers
        .suspend(actor, id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/unsuspend`: clear a suspension.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/unsuspend",
    operation_id = "unsuspendServer",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn unsuspend(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .unsuspend(actor, id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/iso`: attach an ISO to a CD-ROM slot.
///
/// # Errors
///
/// Returns `404` for an invisible server or unknown ISO, `409` when the slot
/// is occupied, and `422` for an ISO not available on the node.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/iso",
    operation_id = "attachServerIso",
    request_body = AttachIsoRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn attach_iso(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AttachIsoRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    validate_iso(&state, actor.clone(), server.node_id(), &request.iso_id).await?;
    let iso_id = request
        .iso_id
        .parse::<domain_media::IsoId>()
        .map_err(ApiError::from)?
        .as_uuid();
    let slot = parse_slot(&request.slot)?;
    let server = state
        .servers
        .attach_iso(actor, server.id(), iso_id, slot, request.boot)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&server)))
}

/// `DELETE /servers/{id}/iso`: detach the ISO from a CD-ROM slot.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for an unknown slot.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/iso",
    operation_id = "detachServerIso",
    request_body = DetachIsoRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn detach_iso(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DetachIsoRequest>,
) -> Result<Json<ServerView>, ApiError> {
    let slot = parse_slot(&request.slot)?;
    let id = parse_server(&id)?;
    let (_, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .detach_iso(actor, id, slot)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&server)))
}
/// Build the lifecycle subrouter.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/servers/{id}/rebuild", route_post(rebuild))
        .route("/api/v1/servers/{id}/reinstall", route_post(reinstall))
        .route("/api/v1/servers/{id}/clone", route_post(clone))
        .route(
            "/api/v1/servers/{id}/rescue",
            route_post(rescue).delete(disable_rescue),
        )
        .route("/api/v1/servers/{id}/lock", route_put(set_lock))
        .route("/api/v1/servers/{id}/hostname", route_put(set_hostname))
        .route(
            "/api/v1/servers/{id}/root-password",
            route_put(set_root_password),
        )
        .route("/api/v1/servers/{id}/notes", route_put(set_notes))
        .route(
            "/api/v1/servers/{id}/configuration",
            route_put(set_configuration),
        )
        .route("/api/v1/servers/{id}/resize", route_post(resize))
        .route("/api/v1/servers/{id}/plan", route_post(upgrade_plan))
        .route("/api/v1/servers/{id}/migrate", route_post(migrate))
        .route(
            "/api/v1/servers/{id}/migrate-disk",
            route_post(migrate_disk),
        )
        .route(
            "/api/v1/servers/{id}/self-shutdown",
            route_put(set_self_shutdown),
        )
        .route("/api/v1/servers/{id}/suspend", route_post(suspend))
        .route("/api/v1/servers/{id}/unsuspend", route_post(unsuspend))
        .route(
            "/api/v1/servers/{id}/iso",
            route_post(attach_iso).delete(detach_iso),
        )
}

/// Apply an advanced configuration request onto a server's current config.
fn apply_advanced(server: &Server, request: AdvancedRequest) -> Result<AdvancedConfig, ApiError> {
    let mut advanced = server.advanced().clone();
    if let Some(order) = request.boot_order {
        let devices = order
            .iter()
            .map(|name| match name.as_str() {
                "disk" => Ok(BootDevice::Disk),
                "cdrom" => Ok(BootDevice::CdRom),
                "network" => Ok(BootDevice::Network),
                other => Err(DomainError::validation(
                    "boot_order",
                    format!("unknown boot device `{other}`"),
                )),
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(ApiError::from)?;
        advanced.set_boot_order(devices).map_err(ApiError::from)?;
    }
    if let Some(mode) = request.cpu_mode {
        let mode = match mode.as_str() {
            "host-passthrough" => CpuMode::HostPassthrough,
            "host-model" => CpuMode::HostModel,
            other => CpuMode::custom(other.to_owned()).map_err(ApiError::from)?,
        };
        advanced.set_cpu_mode(mode);
    }
    if let Some([sockets, cores, threads]) = request.cpu_topology {
        advanced
            .set_cpu_topology(server.spec().cores(), sockets, cores, threads)
            .map_err(ApiError::from)?;
    }
    if let Some(pinning) = request.cpu_pinning {
        let node_cores = u16::try_from(server.spec().cores().max(1)).unwrap_or(u16::MAX);
        advanced
            .set_cpu_pinning(pinning, node_cores)
            .map_err(ApiError::from)?;
    }
    if let Some(enabled) = request.numa {
        let numa = NumaConfig::new(enabled, request.numa_node).map_err(ApiError::from)?;
        advanced.set_numa(numa);
    }
    if let Some(cache) = request.disk_cache {
        let mode = match cache.as_str() {
            "none" => DiskCacheMode::None,
            "writethrough" => DiskCacheMode::WriteThrough,
            "writeback" => DiskCacheMode::WriteBack,
            "directsync" => DiskCacheMode::DirectSync,
            "unsafe" => DiskCacheMode::Unsafe,
            other => {
                return Err(DomainError::validation(
                    "disk_cache",
                    format!("unknown cache mode `{other}`"),
                )
                .into());
            }
        };
        advanced.set_disk_cache(mode);
    }
    if let Some(mode) = request.io_mode {
        let mode = match mode.as_str() {
            "threads" => IoMode::Threads,
            "native" => IoMode::Native,
            other => {
                return Err(DomainError::validation(
                    "io_mode",
                    format!("unknown io mode `{other}`"),
                )
                .into());
            }
        };
        advanced.set_io_mode(mode);
    }
    if let Some(limit) = request.iops_limit {
        advanced
            .set_iops_limit(Some(limit))
            .map_err(ApiError::from)?;
    }
    if let Some(limit) = request.disk_bandwidth_limit_mbps {
        advanced
            .set_disk_bandwidth_limit_mbps(Some(limit))
            .map_err(ApiError::from)?;
    }
    if let Some(ratio) = request.memory_overcommit {
        let ratio = OvercommitRatio::from_ratio(ratio).map_err(ApiError::from)?;
        advanced.set_memory_overcommit(ratio);
    }
    if let Some(enabled) = request.mac_anti_spoofing {
        advanced.set_mac_anti_spoofing(enabled);
    }
    Ok(advanced)
}
