//! `/storage` and `/volumes`: pools, storage servers, volumes, disks, and health.

use std::str::FromStr;

use app_storage::{NewNodePool, NewPool, NewVolume, PoolSource, UpdateNodePool};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get as route_get, patch as route_patch, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_storage::{
    OrphanedDisk, OrphanedDiskId, PoolId, PoolKind, RaidArray, ServerDisk, SmartReport,
    StoragePool, StorageServer, StorageServerKind, Volume, VolumeId,
};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One storage pool as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PoolView {
    /// The pool id.
    pub id: String,
    /// The pool name.
    pub name: String,
    /// The backend kind.
    pub kind: String,
    /// The path or backend configuration.
    pub path: String,
    /// Associated node ids.
    pub nodes: Vec<String>,
    /// Total space in bytes, when known.
    pub total_bytes: Option<u64>,
    /// Used space in bytes, when known.
    pub used_bytes: Option<u64>,
    /// Free space in bytes, when known.
    pub free_bytes: Option<u64>,
}

/// What an administrator posts to create a pool.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreatePool {
    /// The pool name.
    pub name: String,
    /// The backend kind: `file`, `lvm`, `zfs`, `ceph`, or `other`.
    pub kind: String,
    /// The path or backend configuration.
    pub path: String,
}

/// Where an Incus storage pool keeps its data.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PoolSourceView {
    /// `directory`, `zfs_dataset`, `lvm_volume_group`, or `ceph_pool`.
    pub kind: String,
    /// The host directory path for a directory pool.
    #[serde(default)]
    pub path: Option<String>,
    /// The ZFS dataset name.
    #[serde(default)]
    pub dataset: Option<String>,
    /// The LVM volume group name.
    #[serde(default)]
    pub volume_group: Option<String>,
    /// The Ceph pool name.
    #[serde(default)]
    pub pool: Option<String>,
}

/// What an administrator posts to create a pool on a node.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateNodePool {
    /// The pool name.
    pub name: String,
    /// The Incus driver: `dir`, `zfs`, `lvm`, or `ceph`.
    pub driver: String,
    /// Where the pool keeps its data.
    pub source: PoolSourceView,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: std::collections::BTreeMap<String, String>,
}

/// What an administrator posts to update a pool on a node.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateNodePoolRequest {
    /// A replacement source, when it changes.
    #[serde(default)]
    pub source: Option<PoolSourceView>,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: std::collections::BTreeMap<String, String>,
}

/// One storage pool as a node reports it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodePoolView {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// Total space in bytes, when known.
    pub total_bytes: Option<u64>,
    /// Used space in bytes, when known.
    pub used_bytes: Option<u64>,
}

/// One storage server as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StorageServerView {
    /// The storage server id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The transport kind.
    pub kind: String,
    /// The address.
    pub address: String,
    /// Whether credentials are stored, without exposing them.
    pub has_credentials: bool,
    /// Allowed node ids.
    pub nodes: Vec<String>,
}

/// What an administrator posts to register a storage server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateStorageServer {
    /// The display name.
    pub name: String,
    /// `ssh` or `network`.
    pub kind: String,
    /// The address.
    pub address: String,
}

/// One volume as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VolumeView {
    /// The volume id.
    pub id: String,
    /// The volume name.
    pub name: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The pool holding it.
    pub pool_id: String,
    /// The attached server, when any.
    pub server_id: Option<String>,
    /// The disk format.
    pub format: String,
}

/// What a caller posts to create a volume.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateVolume {
    /// The volume name.
    pub name: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The pool id.
    pub pool_id: String,
    /// The disk format (`raw` or `qcow2`).
    pub format: String,
}

/// What a caller posts to resize a volume.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResizeVolume {
    /// The new size in gigabytes.
    pub size_gb: u64,
}

/// What a caller posts to attach a volume.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AttachVolume {
    /// The server id.
    pub server_id: String,
    /// Whether to hot-plug while running.
    #[serde(default)]
    pub hot_plug: bool,
}

/// What a caller posts to detach a volume.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DetachVolume {
    /// Whether the node supports hot-unplug.
    #[serde(default)]
    pub hot_unplug: bool,
}

/// One server disk as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerDiskView {
    /// The server id.
    pub server_id: String,
    /// The node id.
    pub node_id: String,
    /// The pool id.
    pub pool_id: String,
    /// The disk name.
    pub name: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The disk format.
    pub format: String,
}
/// The filters, sort, and page of server volume lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VolumeListQuery {
    /// Only volumes whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only volumes whose format contains this text, ignoring case.
    pub format: Option<String>,
    /// Sort key: `name`, `size_gb`, `pool_id`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the volume label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of server disk lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ServerDiskListQuery {
    /// Only disks whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only disks whose format contains this text, ignoring case.
    pub format: Option<String>,
    /// Sort key: `name`, `pool_id`, or `size_gb`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the disk label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// One orphaned disk as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrphanView {
    /// The orphan id.
    pub id: String,
    /// The node id.
    pub node_id: String,
    /// The pool id.
    pub pool_id: String,
    /// The disk name.
    pub name: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The disk format.
    pub format: String,
}

/// One SMART report as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SmartView {
    /// The device path.
    pub device: String,
    /// `healthy`, `failing`, or `unknown`.
    pub status: String,
}

/// One RAID array as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RaidView {
    /// The array name.
    pub name: String,
    /// The RAID level.
    pub level: String,
    /// `healthy`, `degraded`, `failed`, or `unknown`.
    pub status: String,
    /// Member devices.
    pub members: Vec<String>,
}

/// The node health view.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeHealthView {
    /// SMART reports.
    pub smart: Vec<SmartView>,
    /// RAID arrays.
    pub raid: Vec<RaidView>,
}

/// `GET /storage/pools`: every storage pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/storage/pools",
    operation_id = "listStoragePools",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<PoolView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_pools(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<PoolView>>, ApiError> {
    actor.require(Permission::StorageList)?;
    let pools = state.storage.list_pools().await.map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        pools.iter().map(pool_view).collect(),
        |view| format!("{} {}", view.name, view.path),
    )))
}

/// `POST /storage/pools`: register a pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/storage/pools",
    operation_id = "createStoragePool",
    request_body = CreatePool,
    responses((status = 201, body = PoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_pool(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreatePool>,
) -> Result<(StatusCode, Json<PoolView>), ApiError> {
    actor.require(Permission::StorageCreate)?;
    let kind = PoolKind::from_str(&request.kind).map_err(ApiError::from)?;
    let pool = state
        .storage
        .create_pool(NewPool {
            name: request.name,
            kind,
            path: request.path,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(pool_view(&pool))))
}

/// `DELETE /storage/pools/{id}`: delete a pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, and `409`
/// when in use.
#[utoipa::path(
    delete,
    path = "/api/v1/storage/pools/{id}",
    operation_id = "deleteStoragePool",
    params(("id" = String, description = "The pool id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_pool(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageDelete)?;
    let id: PoolId = id.parse().map_err(ApiError::from)?;
    state
        .storage
        .delete_pool(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /storage/nodes/{id}/capacity`: refresh pool capacity from a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator and propagates node failures.
#[utoipa::path(
    post,
    path = "/api/v1/storage/nodes/{id}/capacity",
    operation_id = "refreshStorageCapacity",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "refreshed"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn refresh_capacity(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageUpdate)?;
    let node = parse_node(&id)?;
    state
        .storage
        .refresh_capacity(node)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /storage/nodes/{id}/pools`: the pools a node reports.
///
/// # Errors
///
/// Returns `403` for a non-administrator and propagates node failures.
#[utoipa::path(
    get,
    path = "/api/v1/storage/nodes/{id}/pools",
    operation_id = "listNodeStoragePools",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = Vec<NodePoolView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_node_pools(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<NodePoolView>>, ApiError> {
    actor.require(Permission::StorageList)?;
    let pools = state
        .storage
        .list_node_pools(parse_node(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        pools
            .iter()
            .map(|pool| NodePoolView {
                name: pool.name.clone(),
                driver: pool.kind.clone(),
                total_bytes: pool.total_bytes,
                used_bytes: pool.used_bytes,
            })
            .collect(),
    ))
}

/// `POST /storage/nodes/{id}/pools`: create an Incus pool on a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `409` for an existing pool, `422`
/// for invalid fields, and `503` when the node is unreachable.
#[utoipa::path(
    post,
    path = "/api/v1/storage/nodes/{id}/pools",
    operation_id = "createNodeStoragePool",
    request_body = CreateNodePool,
    params(("id" = String, description = "The node id")),
    responses((status = 201, body = PoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation"), (status = 503, description = "node unreachable"))
)]
pub async fn create_node_pool(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateNodePool>,
) -> Result<(StatusCode, Json<PoolView>), ApiError> {
    actor.require(Permission::StorageCreate)?;
    let source = parse_pool_source(&request.source)?;
    let pool = state
        .storage
        .create_node_pool(
            parse_node(&id)?,
            NewNodePool {
                name: request.name,
                driver: request.driver,
                source,
                configuration: request.configuration,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(pool_view(&pool))))
}

/// `PATCH /storage/nodes/{id}/pools/{name}`: update an Incus pool on a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, `422` for
/// invalid fields, and `503` when the node is unreachable.
#[utoipa::path(
    patch,
    path = "/api/v1/storage/nodes/{id}/pools/{name}",
    operation_id = "updateNodeStoragePool",
    request_body = UpdateNodePoolRequest,
    params(("id" = String, description = "The node id"), ("name" = String, description = "The pool name")),
    responses((status = 200, body = PoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"), (status = 503, description = "node unreachable"))
)]
pub async fn update_node_pool(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
    Json(request): Json<UpdateNodePoolRequest>,
) -> Result<Json<PoolView>, ApiError> {
    actor.require(Permission::StorageUpdate)?;
    let source = request.source.as_ref().map(parse_pool_source).transpose()?;
    let pool = state
        .storage
        .update_node_pool(
            parse_node(&id)?,
            &name,
            UpdateNodePool {
                source,
                configuration: request.configuration,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `DELETE /storage/nodes/{id}/pools/{name}`: delete an Incus pool on a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `409` when the pool holds volumes,
/// and `503` when the node is unreachable.
#[utoipa::path(
    delete,
    path = "/api/v1/storage/nodes/{id}/pools/{name}",
    operation_id = "deleteNodeStoragePool",
    params(("id" = String, description = "The node id"), ("name" = String, description = "The pool name")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 503, description = "node unreachable"))
)]
pub async fn delete_node_pool(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageDelete)?;
    state
        .storage
        .delete_node_pool(parse_node(&id)?, &name)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /storage/servers`: every storage server.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/storage/servers",
    operation_id = "listStorageServers",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<StorageServerView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_storage_servers(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<StorageServerView>>, ApiError> {
    actor.require(Permission::StorageList)?;
    let servers = state
        .storage
        .list_storage_servers()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        servers.iter().map(storage_server_view).collect(),
        |view| format!("{} {}", view.name, view.address),
    )))
}

/// `POST /storage/servers`: register a storage server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/storage/servers",
    operation_id = "createStorageServer",
    request_body = CreateStorageServer,
    responses((status = 201, body = StorageServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_storage_server(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateStorageServer>,
) -> Result<(StatusCode, Json<StorageServerView>), ApiError> {
    actor.require(Permission::StorageCreate)?;
    let kind = match request.kind.as_str() {
        "ssh" => StorageServerKind::Ssh,
        "network" => StorageServerKind::Network,
        other => {
            return Err(ApiError::from(leaf_kernel::error::DomainError::validation(
                "kind",
                format!("unknown storage server kind `{other}`"),
            )));
        }
    };
    let server = state
        .storage
        .create_storage_server(request.name, kind, request.address)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(storage_server_view(&server))))
}

/// `GET /volumes`: every volume.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/volumes",
    operation_id = "listVolumes",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<VolumeView>), (status = 401, description = "no session"))
)]
pub async fn list_volumes(
    _user: CurrentUser,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<VolumeView>>, ApiError> {
    let volumes = state.storage.list_volumes().await.map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        volumes.iter().map(volume_view).collect(),
        |view| format!("{} {}", view.name, view.format),
    )))
}

/// `POST /volumes`: create a volume.
///
/// # Errors
///
/// Returns `404` for an unknown pool, `409` for no free space or a duplicate
/// name, and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/volumes",
    operation_id = "createVolume",
    request_body = CreateVolume,
    responses((status = 201, body = VolumeView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_volume(
    _user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<CreateVolume>,
) -> Result<(StatusCode, Json<VolumeView>), ApiError> {
    let pool_id: PoolId = request.pool_id.parse().map_err(ApiError::from)?;
    let volume = state
        .storage
        .create_volume(NewVolume {
            name: request.name,
            size_gb: request.size_gb,
            pool_id,
            format: request.format,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(volume_view(&volume))))
}

/// `POST /volumes/{id}/resize`: grow a volume.
///
/// # Errors
///
/// Returns `404` for an unknown volume, `409` when attached or out of space,
/// and `422` for a shrinking size.
#[utoipa::path(
    post,
    path = "/api/v1/volumes/{id}/resize",
    operation_id = "resizeVolume",
    request_body = ResizeVolume,
    params(("id" = String, description = "The volume id")),
    responses((status = 200, body = VolumeView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn resize_volume(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ResizeVolume>,
) -> Result<Json<VolumeView>, ApiError> {
    let id: VolumeId = id.parse().map_err(ApiError::from)?;
    let volume = state
        .storage
        .resize_volume(id, request.size_gb)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(volume_view(&volume)))
}

/// `DELETE /volumes/{id}`: delete a detached volume.
///
/// # Errors
///
/// Returns `404` for an unknown volume and `409` when attached.
#[utoipa::path(
    delete,
    path = "/api/v1/volumes/{id}",
    operation_id = "deleteVolume",
    params(("id" = String, description = "The volume id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_volume(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: VolumeId = id.parse().map_err(ApiError::from)?;
    state
        .storage
        .delete_volume(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /volumes/{id}/attach`: attach a volume to a server.
///
/// # Errors
///
/// Returns `404` for an unknown volume or server, `409` when attached
/// elsewhere or the server is locked or rescuing, and `422` when hot-plug is
/// unsupported.
#[utoipa::path(
    post,
    path = "/api/v1/volumes/{id}/attach",
    operation_id = "attachVolume",
    request_body = AttachVolume,
    params(("id" = String, description = "The volume id")),
    responses((status = 200, body = VolumeView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "unsupported"))
)]
pub async fn attach_volume(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AttachVolume>,
) -> Result<Json<VolumeView>, ApiError> {
    let id: VolumeId = id.parse().map_err(ApiError::from)?;
    let server_id: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let volume = state
        .storage
        .attach_volume(id, server_id, request.hot_plug)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(volume_view(&volume)))
}

/// `POST /volumes/{id}/detach`: detach a volume from its server.
///
/// # Errors
///
/// Returns `404` for an unknown volume and `409` when detached or the server
/// is running without hot-unplug.
#[utoipa::path(
    post,
    path = "/api/v1/volumes/{id}/detach",
    operation_id = "detachVolume",
    request_body = DetachVolume,
    params(("id" = String, description = "The volume id")),
    responses((status = 200, body = VolumeView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn detach_volume(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DetachVolume>,
) -> Result<Json<VolumeView>, ApiError> {
    let id: VolumeId = id.parse().map_err(ApiError::from)?;
    let volume = state
        .storage
        .detach_volume(id, request.hot_unplug)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(volume_view(&volume)))
}
/// `GET /servers/{id}/volumes`: volumes attached to a server.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/volumes",
    operation_id = "listServerVolumes",
    params(("id" = String, description = "The server id"), VolumeListQuery),
    responses((status = 200, body = http_core::PageOf<VolumeView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_volumes(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<VolumeListQuery>,
) -> Result<Json<Page<VolumeView>>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let name = text_filter(query.name.as_deref());
    let format = text_filter(query.format.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "size_gb", "pool_id", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let volumes = state
        .storage
        .server_volumes(server)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<VolumeView> = volumes
        .iter()
        .map(volume_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.format, format.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "size_gb" => format!("{:010}", view.size_gb),
        "pool_id" => view.pool_id.clone(),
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
        format!("{} {}", view.name, view.format)
    })))
}

/// `GET /servers/{id}/disks`: disks attached to a server.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/disks",
    operation_id = "listServerDisks",
    params(("id" = String, description = "The server id"), ServerDiskListQuery),
    responses((status = 200, body = http_core::PageOf<ServerDiskView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn server_disks(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ServerDiskListQuery>,
) -> Result<Json<Page<ServerDiskView>>, ApiError> {
    actor.require(Permission::StorageView)?;
    let name = text_filter(query.name.as_deref());
    let format = text_filter(query.format.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "pool_id", "size_gb"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let disks = state
        .storage
        .server_disks(parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ServerDiskView> = disks
        .iter()
        .map(server_disk_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.format, format.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "pool_id" => view.pool_id.clone(),
        "size_gb" => format!("{:010}", view.size_gb),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.format)
    })))
}

/// `GET /storage/orphans`: orphaned disks.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/storage/orphans",
    operation_id = "listOrphanedDisks",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<OrphanView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_orphans(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<OrphanView>>, ApiError> {
    actor.require(Permission::StorageList)?;
    let orphans = state.storage.list_orphans().await.map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        orphans.iter().map(orphan_view).collect(),
        |view| format!("{} {}", view.name, view.format),
    )))
}

/// `DELETE /storage/orphans/{id}`: remove an orphaned disk with confirmation.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown orphan, and
/// `422` without `confirm=true`.
#[utoipa::path(
    delete,
    path = "/api/v1/storage/orphans/{id}",
    operation_id = "removeOrphanedDisk",
    params(("id" = String, description = "The orphan id"), ("confirm" = Option<bool>, Query, description = "Confirm removal")),
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "confirmation required"))
)]
pub async fn remove_orphan(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<ConfirmQuery>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageDelete)?;
    let id: OrphanedDiskId = id.parse().map_err(ApiError::from)?;
    state
        .storage
        .remove_orphan(id, query.confirm.unwrap_or(false))
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The confirmation query of orphan removal.
#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmQuery {
    /// Explicit confirmation.
    pub confirm: Option<bool>,
}

/// `POST /storage/nodes/{id}/orphans`: refresh orphaned disks from a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    post,
    path = "/api/v1/storage/nodes/{id}/orphans",
    operation_id = "refreshOrphanedDisks",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "refreshed"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn refresh_orphans(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageUpdate)?;
    state
        .storage
        .refresh_orphans(parse_node(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /storage/nodes/{id}/health`: SMART and RAID health.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/storage/nodes/{id}/health",
    operation_id = "nodeStorageHealth",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeHealthView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn node_health(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeHealthView>, ApiError> {
    actor.require(Permission::StorageView)?;
    let node = parse_node(&id)?;
    let smart = state
        .storage
        .smart_reports(node)
        .await
        .map_err(ApiError::from)?;
    let raid = state
        .storage
        .raid_arrays(node)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(NodeHealthView {
        smart: smart.iter().map(smart_view).collect(),
        raid: raid.iter().map(raid_view).collect(),
    }))
}

/// `POST /storage/nodes/{id}/health`: refresh SMART and RAID reports.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    post,
    path = "/api/v1/storage/nodes/{id}/health",
    operation_id = "refreshNodeStorageHealth",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "refreshed"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn refresh_health(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::StorageUpdate)?;
    let node = parse_node(&id)?;
    state
        .storage
        .refresh_smart(node)
        .await
        .map_err(ApiError::from)?;
    state
        .storage
        .refresh_raid(node)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

fn parse_node(id: &str) -> Result<NodeId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))
}

fn parse_server(id: &str) -> Result<ServerId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_pool_source(view: &PoolSourceView) -> Result<PoolSource, ApiError> {
    let missing = |field: &'static str| {
        ApiError::from(leaf_kernel::error::DomainError::validation(
            field, "missing",
        ))
    };
    match view.kind.as_str() {
        "directory" => Ok(PoolSource::Directory {
            path: view.path.clone().ok_or_else(|| missing("path"))?,
        }),
        "zfs_dataset" => Ok(PoolSource::ZfsDataset {
            dataset: view.dataset.clone().ok_or_else(|| missing("dataset"))?,
        }),
        "lvm_volume_group" => Ok(PoolSource::LvmVolumeGroup {
            volume_group: view
                .volume_group
                .clone()
                .ok_or_else(|| missing("volume_group"))?,
        }),
        "ceph_pool" => Ok(PoolSource::CephPool {
            pool: view.pool.clone().ok_or_else(|| missing("pool"))?,
        }),
        other => Err(ApiError::from(leaf_kernel::error::DomainError::validation(
            "kind",
            format!("unknown pool source kind `{other}`"),
        ))),
    }
}

fn pool_view(pool: &StoragePool) -> PoolView {
    let capacity = pool.capacity();
    PoolView {
        id: pool.id().to_string(),
        name: pool.name().to_owned(),
        kind: pool.kind().as_str().to_owned(),
        path: pool.path().to_owned(),
        nodes: pool.nodes().iter().map(ToString::to_string).collect(),
        total_bytes: capacity.total_bytes(),
        used_bytes: capacity.used_bytes(),
        free_bytes: capacity.free_bytes(),
    }
}

fn storage_server_view(server: &StorageServer) -> StorageServerView {
    StorageServerView {
        id: server.id().to_string(),
        name: server.name().to_owned(),
        kind: server.kind().as_str().to_owned(),
        address: server.address().to_owned(),
        has_credentials: server.has_credentials(),
        nodes: server.nodes().iter().map(ToString::to_string).collect(),
    }
}

fn volume_view(volume: &Volume) -> VolumeView {
    VolumeView {
        id: volume.id().to_string(),
        name: volume.name().to_owned(),
        size_gb: volume.size_gb(),
        pool_id: volume.pool_id().to_string(),
        server_id: volume.server_id().map(|id| id.to_string()),
        format: volume.format().to_owned(),
    }
}

fn server_disk_view(disk: &ServerDisk) -> ServerDiskView {
    ServerDiskView {
        server_id: disk.server_id().to_string(),
        node_id: disk.node_id().to_string(),
        pool_id: disk.pool_id().to_string(),
        name: disk.name().to_owned(),
        size_gb: disk.size_gb(),
        format: disk.format().to_owned(),
    }
}

fn orphan_view(orphan: &OrphanedDisk) -> OrphanView {
    OrphanView {
        id: orphan.id().to_string(),
        node_id: orphan.node_id().to_string(),
        pool_id: orphan.pool_id().to_string(),
        name: orphan.name().to_owned(),
        size_gb: orphan.size_gb(),
        format: orphan.format().to_owned(),
    }
}

fn smart_view(report: &SmartReport) -> SmartView {
    SmartView {
        device: report.device().to_owned(),
        status: match report.status() {
            domain_storage::SmartStatus::Healthy => "healthy",
            domain_storage::SmartStatus::Failing => "failing",
            domain_storage::SmartStatus::Unknown => "unknown",
        }
        .to_owned(),
    }
}

fn raid_view(array: &RaidArray) -> RaidView {
    RaidView {
        name: array.name().to_owned(),
        level: array.level().to_owned(),
        status: match array.status() {
            domain_storage::RaidStatus::Healthy => "healthy",
            domain_storage::RaidStatus::Degraded => "degraded",
            domain_storage::RaidStatus::Failed => "failed",
            domain_storage::RaidStatus::Unknown => "unknown",
        }
        .to_owned(),
        members: array.members().iter().cloned().collect(),
    }
}

/// Build the storage router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/storage/pools",
            route_get(list_pools).post(create_pool),
        )
        .route("/api/v1/storage/pools/{id}", delete(delete_pool))
        .route(
            "/api/v1/storage/nodes/{id}/capacity",
            route_post(refresh_capacity),
        )
        .route(
            "/api/v1/storage/servers",
            route_get(list_storage_servers).post(create_storage_server),
        )
        .route(
            "/api/v1/volumes",
            route_get(list_volumes).post(create_volume),
        )
        .route("/api/v1/volumes/{id}", delete(delete_volume))
        .route("/api/v1/volumes/{id}/resize", route_post(resize_volume))
        .route(
            "/api/v1/storage/nodes/{id}/pools",
            route_get(list_node_pools).post(create_node_pool),
        )
        .route(
            "/api/v1/storage/nodes/{id}/pools/{name}",
            route_patch(update_node_pool).delete(delete_node_pool),
        )
        .route("/api/v1/volumes/{id}/attach", route_post(attach_volume))
        .route("/api/v1/volumes/{id}/detach", route_post(detach_volume))
        .route("/api/v1/servers/{id}/volumes", route_get(server_volumes))
        .route("/api/v1/servers/{id}/disks", route_get(server_disks))
        .route("/api/v1/storage/orphans", route_get(list_orphans))
        .route("/api/v1/storage/orphans/{id}", delete(remove_orphan))
        .route(
            "/api/v1/storage/nodes/{id}/orphans",
            route_post(refresh_orphans),
        )
        .route(
            "/api/v1/storage/nodes/{id}/health",
            route_get(node_health).post(refresh_health),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_pools,
            create_pool,
            delete_pool,
            refresh_capacity,
            list_storage_servers,
            list_node_pools,
            create_node_pool,
            update_node_pool,
            delete_node_pool,
            create_storage_server,
            list_volumes,
            create_volume,
            resize_volume,
            delete_volume,
            attach_volume,
            detach_volume,
            server_volumes,
            server_disks,
            list_orphans,
            remove_orphan,
            refresh_orphans,
            node_health,
            refresh_health
        ),
        components(schemas(
            PoolView,
            CreatePool,
            StorageServerView,
            PoolSourceView,
            CreateNodePool,
            UpdateNodePoolRequest,
            NodePoolView,
            CreateStorageServer,
            VolumeView,
            CreateVolume,
            ResizeVolume,
            AttachVolume,
            DetachVolume,
            ServerDiskView,
            OrphanView,
            SmartView,
            RaidView,
            NodeHealthView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
