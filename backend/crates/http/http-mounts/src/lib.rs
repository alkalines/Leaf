//! `/mounts`: mount administration, associations, and server mount attach.

use std::collections::BTreeSet;

use app_mounts::{MountChanges, NewMount};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_access::{Permission, ServerPermission};
use domain_mounts::{Mount, MountId};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::id::{EggId, NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// The body that creates or replaces a mount.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MountRequest {
    /// The unique display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The source path on the node.
    pub source: String,
    /// The target path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    #[serde(default)]
    pub read_only: bool,
    /// Whether a server user may attach it.
    #[serde(default)]
    pub user_mountable: bool,
}

impl MountRequest {
    fn into_new(self) -> NewMount {
        NewMount {
            name: self.name,
            description: self.description,
            source: self.source,
            target: self.target,
            read_only: self.read_only,
            user_mountable: self.user_mountable,
        }
    }

    fn into_changes(self) -> MountChanges {
        MountChanges {
            name: self.name,
            description: self.description,
            source: self.source,
            target: self.target,
            read_only: self.read_only,
            user_mountable: self.user_mountable,
        }
    }
}

/// The body that associates a mount with a node.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NodeAssociation {
    /// The node id.
    pub node_id: String,
}

/// The body that associates a mount with an egg.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EggAssociation {
    /// The egg id.
    pub egg_id: String,
}

/// The body that associates a mount with a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ServerAssociation {
    /// The server id.
    pub server_id: String,
}

/// The body that attaches a mount to a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MountAssociation {
    /// The mount id.
    pub mount_id: String,
}

/// One mount as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MountView {
    /// The mount id.
    pub id: String,
    /// The unique display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The source path on the node.
    pub source: String,
    /// The target path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    pub read_only: bool,
    /// Whether a server user may attach it.
    pub user_mountable: bool,
    /// The nodes the mount is restricted to.
    pub nodes: Vec<String>,
    /// The eggs the mount is restricted to.
    pub eggs: Vec<String>,
    /// The servers the mount is attached to directly.
    pub servers: Vec<String>,
}

impl From<&Mount> for MountView {
    fn from(mount: &Mount) -> Self {
        Self {
            id: mount.id().to_string(),
            name: mount.name().to_owned(),
            description: mount.description().map(ToOwned::to_owned),
            source: mount.source().to_owned(),
            target: mount.target().to_owned(),
            read_only: mount.read_only(),
            user_mountable: mount.user_mountable(),
            nodes: mount.nodes().iter().map(ToString::to_string).collect(),
            eggs: mount.eggs().iter().map(ToString::to_string).collect(),
            servers: mount.servers().iter().map(ToString::to_string).collect(),
        }
    }
}
/// The filters, sort, and page of mount association lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MountAssociationQuery {
    /// Only ids containing this text, ignoring case.
    pub id: Option<String>,
    /// Sort key: `id`; defaults to `id`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the id.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of `GET /servers/{id}/mounts`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ServerMountQuery {
    /// Only mounts whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only mounts whose target path contains this text, ignoring case.
    pub target: Option<String>,
    /// Sort key: `name`, `target`, `source`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the mount label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of `GET /mounts`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MountListQuery {
    /// Only mounts whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only mounts whose target path contains this text, ignoring case.
    pub target: Option<String>,
    /// Only mounts whose source path contains this text, ignoring case.
    pub source: Option<String>,
    /// Sort key: `name`, `target`, `source`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the mount label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /mounts`: every mount visible to the caller, filtered and sorted.
///
/// # Errors
///
/// Returns `403` without mount list permission.
#[utoipa::path(get, path = "/api/v1/mounts", operation_id = "listMounts", params(MountListQuery), responses((status = 200, body = http_core::PageOf<MountView>), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<MountListQuery>,
) -> Result<Json<Page<MountView>>, ApiError> {
    actor.require(Permission::MountList)?;
    let name = text_filter(query.name.as_deref());
    let target = text_filter(query.target.as_deref());
    let source = text_filter(query.source.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "target", "source", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let mounts = state
        .mounts
        .list(allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<MountView> = mounts
        .iter()
        .map(MountView::from)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.target, target.as_deref()))
        .filter(|view| text_matches(&view.source, source.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "target" => view.target.clone(),
        "source" => view.source.clone(),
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
        format!("{} {}", view.name, view.target)
    })))
}

/// `POST /mounts`: define a mount.
///
/// # Errors
///
/// Returns `403` without mount create permission, `409` for a taken name, and
/// `422` for an invalid name or path.
#[utoipa::path(post, path = "/api/v1/mounts", operation_id = "createMount", request_body = MountRequest, responses((status = 201, body = MountView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn create(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<MountRequest>,
) -> Result<(StatusCode, Json<MountView>), ApiError> {
    actor.require(Permission::MountCreate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let mount = state
        .mounts
        .create(request.into_new(), allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminMountCreated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        Vec::new(),
        serde_json::json!({
            "mount": mount.id().to_string(),
            "name": mount.name(),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(MountView::from(&mount))))
}

/// `GET /mounts/{id}`: one mount.
///
/// # Errors
///
/// Returns `403` without mount view permission and `404` when absent or
/// outside the caller's node scope.
#[utoipa::path(get, path = "/api/v1/mounts/{id}", operation_id = "getMount", params(("id" = String, description = "The mount id")), responses((status = 200, body = MountView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn get(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<MountView>, ApiError> {
    actor.require(Permission::MountView)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let id = parse_id(&id)?;
    let mount = state
        .mounts
        .find(id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(MountView::from(&mount)))
}

/// `PATCH /mounts/{id}`: replace a mount's fields.
///
/// # Errors
///
/// Returns `403` without mount update permission, `404` when absent or
/// invisible, `409` for a taken name, and `422` for an invalid name or path.
#[utoipa::path(patch, path = "/api/v1/mounts/{id}", operation_id = "updateMount", request_body = MountRequest, params(("id" = String, description = "The mount id")), responses((status = 200, body = MountView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn update(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MountRequest>,
) -> Result<Json<MountView>, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let id = parse_id(&id)?;
    let before = state
        .mounts
        .find(id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    let mount = state
        .mounts
        .update(id, request.into_changes(), allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    let changes =
        domain_audit::field_changes(&mount_audit_json(&before), &mount_audit_json(&mount));
    if !changes.is_empty() {
        http_core::record_admin_audit(
            &state,
            &actor,
            domain_audit::AuditEvent::AdminMountUpdated,
            domain_audit::AuditSubject::user(actor.user_id, None),
            changes,
            serde_json::json!({
                "mount": mount.id().to_string(),
                "name": mount.name(),
            }),
        )
        .await?;
    }
    Ok(Json(MountView::from(&mount)))
}

/// `DELETE /mounts/{id}`: delete a mount and its associations.
///
/// # Errors
///
/// Returns `403` without mount delete permission and `404` when absent or
/// invisible.
#[utoipa::path(delete, path = "/api/v1/mounts/{id}", operation_id = "deleteMount", params(("id" = String, description = "The mount id")), responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountDelete)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let id = parse_id(&id)?;
    let mount = state
        .mounts
        .find(id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    state
        .mounts
        .delete(id, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminMountDeleted,
        domain_audit::AuditSubject::user(actor.user_id, None),
        Vec::new(),
        serde_json::json!({
            "mount": id.to_string(),
            "name": mount.name(),
        }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /mounts/{id}/nodes`: the nodes a mount is restricted to.
///
/// # Errors
///
/// Returns `403` without mount view permission and `404` when absent or
/// invisible.
#[utoipa::path(get, path = "/api/v1/mounts/{id}/nodes", operation_id = "listMountNodes", params(("id" = String, description = "The mount id"), MountAssociationQuery), responses((status = 200, body = http_core::PageOf<String>), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_nodes(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<MountAssociationQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    actor.require(Permission::MountView)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let mount = state
        .mounts
        .find(parse_id(&id)?, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    paged_ids(
        mount.nodes().iter().map(ToString::to_string).collect(),
        &query,
    )
}

/// `POST /mounts/{id}/nodes`: restrict a mount to a node.
///
/// # Errors
///
/// Returns `403` without mount update permission or for a node outside the
/// caller's scope, and `404` when the mount is absent or invisible.
#[utoipa::path(post, path = "/api/v1/mounts/{id}/nodes", operation_id = "addMountNode", request_body = NodeAssociation, params(("id" = String, description = "The mount id")), responses((status = 204, description = "associated"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn add_node(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<NodeAssociation>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let node = parse_node(&request.node_id)?;
    state
        .mounts
        .add_node(parse_id(&id)?, node, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /mounts/{id}/nodes/{node_id}`: remove a node restriction.
///
/// # Errors
///
/// Returns `403` without mount update permission and `404` when the mount is
/// absent or invisible.
#[utoipa::path(delete, path = "/api/v1/mounts/{id}/nodes/{node_id}", operation_id = "removeMountNode", params(("id" = String, description = "The mount id"), ("node_id" = String, description = "The node id")), responses((status = 204, description = "removed"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove_node(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, node_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let node = parse_node(&node_id)?;
    state
        .mounts
        .remove_node(parse_id(&id)?, node, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /mounts/{id}/eggs`: the eggs a mount is restricted to.
///
/// # Errors
///
/// Returns `403` without mount view permission and `404` when absent or
/// invisible.
#[utoipa::path(get, path = "/api/v1/mounts/{id}/eggs", operation_id = "listMountEggs", params(("id" = String, description = "The mount id"), MountAssociationQuery), responses((status = 200, body = http_core::PageOf<String>), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_eggs(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<MountAssociationQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    actor.require(Permission::MountView)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let mount = state
        .mounts
        .find(parse_id(&id)?, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    paged_ids(
        mount.eggs().iter().map(ToString::to_string).collect(),
        &query,
    )
}

/// `POST /mounts/{id}/eggs`: restrict a mount to an egg.
///
/// # Errors
///
/// Returns `403` without mount update permission and `404` when the mount is
/// absent or invisible.
#[utoipa::path(post, path = "/api/v1/mounts/{id}/eggs", operation_id = "addMountEgg", request_body = EggAssociation, params(("id" = String, description = "The mount id")), responses((status = 204, description = "associated"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn add_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<EggAssociation>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let egg = parse_egg(&request.egg_id)?;
    state
        .mounts
        .add_egg(parse_id(&id)?, egg, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /mounts/{id}/eggs/{egg_id}`: remove an egg restriction.
///
/// # Errors
///
/// Returns `403` without mount update permission and `404` when the mount is
/// absent or invisible.
#[utoipa::path(delete, path = "/api/v1/mounts/{id}/eggs/{egg_id}", operation_id = "removeMountEgg", params(("id" = String, description = "The mount id"), ("egg_id" = String, description = "The egg id")), responses((status = 204, description = "removed"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, egg_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let egg = parse_egg(&egg_id)?;
    state
        .mounts
        .remove_egg(parse_id(&id)?, egg, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /mounts/{id}/servers`: the servers a mount is attached to directly.
///
/// # Errors
///
/// Returns `403` without mount view permission and `404` when absent or
/// invisible.
#[utoipa::path(get, path = "/api/v1/mounts/{id}/servers", operation_id = "listMountServers", params(("id" = String, description = "The mount id"), MountAssociationQuery), responses((status = 200, body = http_core::PageOf<String>), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_servers(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<MountAssociationQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    actor.require(Permission::MountView)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let mount = state
        .mounts
        .find(parse_id(&id)?, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    paged_ids(
        mount.servers().iter().map(ToString::to_string).collect(),
        &query,
    )
}

/// `POST /mounts/{id}/servers`: attach a mount to a server directly.
///
/// # Errors
///
/// Returns `403` without mount update permission and `404` when the mount is
/// absent or invisible.
#[utoipa::path(post, path = "/api/v1/mounts/{id}/servers", operation_id = "addMountServer", request_body = ServerAssociation, params(("id" = String, description = "The mount id")), responses((status = 204, description = "associated"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn add_server(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ServerAssociation>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let server = parse_server(&request.server_id)?;
    state
        .mounts
        .add_server(parse_id(&id)?, server, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /mounts/{id}/servers/{server_id}`: detach a mount from a server.
///
/// # Errors
///
/// Returns `403` without mount update permission and `404` when the mount is
/// absent or invisible.
#[utoipa::path(delete, path = "/api/v1/mounts/{id}/servers/{server_id}", operation_id = "removeMountServer", params(("id" = String, description = "The mount id"), ("server_id" = String, description = "The server id")), responses((status = 204, description = "removed"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove_server(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, server_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::MountUpdate)?;
    let allowed = allowed_nodes(&state, &actor).await?;
    let server = parse_server(&server_id)?;
    state
        .mounts
        .remove_server(parse_id(&id)?, server, allowed.as_ref())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /servers/{id}/mounts`: the mounts attached to a server.
///
/// # Errors
///
/// Returns `403` without the server's mount read permission and `404` when the
/// server is absent or invisible.
#[utoipa::path(get, path = "/api/v1/servers/{id}/mounts", operation_id = "listServerMounts", params(("id" = String, description = "The server id"), ServerMountQuery), responses((status = 200, body = http_core::PageOf<MountView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_server_mounts(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ServerMountQuery>,
) -> Result<Json<Page<MountView>>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, access) = user.server_access(&state, server_id).await?;
    access
        .require(ServerPermission::MountRead)
        .map_err(ApiError::from)?;
    let name = text_filter(query.name.as_deref());
    let target = text_filter(query.target.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "target", "source", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mounts = state
        .mounts
        .attached_to_server(server.id())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<MountView> = mounts
        .iter()
        .map(MountView::from)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.target, target.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "target" => view.target.clone(),
        "source" => view.source.clone(),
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
        format!("{} {}", view.name, view.target)
    })))
}

fn paged_ids(
    mut ids: Vec<String>,
    query: &MountAssociationQuery,
) -> Result<Json<Page<String>>, ApiError> {
    let filter = text_filter(query.id.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "id", &["id"])?;
    let _ = sort;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    ids.retain(|id| text_matches(id, filter.as_deref()));
    sort_strings(&mut ids, direction, Clone::clone);
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(ids, Clone::clone)))
}

/// `POST /servers/{id}/mounts`: attach a user-mountable mount to a server.
///
/// # Errors
///
/// Returns `403` without the server's mount update permission or when the
/// mount is not user-mountable, and `404` when the server is invisible or the
/// mount is absent.
#[utoipa::path(post, path = "/api/v1/servers/{id}/mounts", operation_id = "attachServerMount", request_body = MountAssociation, params(("id" = String, description = "The server id")), responses((status = 204, description = "attached"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn attach_server_mount(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MountAssociation>,
) -> Result<StatusCode, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, access) = user.server_access(&state, server_id).await?;
    access
        .require(ServerPermission::MountUpdate)
        .map_err(ApiError::from)?;
    let mount_id = parse_id(&request.mount_id)?;
    state
        .mounts
        .attach_to_server(mount_id, server.id())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /servers/{id}/mounts/{mount_id}`: detach a mount from a server.
///
/// # Errors
///
/// Returns `403` without the server's mount update permission and `404` when
/// the server is invisible or the mount is absent.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/mounts/{mount_id}", operation_id = "detachServerMount", params(("id" = String, description = "The server id"), ("mount_id" = String, description = "The mount id")), responses((status = 204, description = "detached"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn detach_server_mount(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, mount_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, access) = user.server_access(&state, server_id).await?;
    access
        .require(ServerPermission::MountUpdate)
        .map_err(ApiError::from)?;
    let mount_id = parse_id(&mount_id)?;
    state
        .mounts
        .detach_from_server(mount_id, server.id())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn allowed_nodes(
    state: &AppState,
    actor: &Actor,
) -> Result<Option<BTreeSet<NodeId>>, ApiError> {
    state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)
}

fn mount_audit_json(mount: &Mount) -> serde_json::Value {
    serde_json::to_value(MountView::from(mount)).unwrap_or_default()
}

fn parse_id(text: &str) -> Result<MountId, ApiError> {
    text.parse().map_err(ApiError::from)
}

fn parse_node(text: &str) -> Result<NodeId, ApiError> {
    text.parse().map_err(ApiError::from)
}

fn parse_egg(text: &str) -> Result<EggId, ApiError> {
    text.parse().map_err(ApiError::from)
}

fn parse_server(text: &str) -> Result<ServerId, ApiError> {
    text.parse().map_err(ApiError::from)
}

/// Build the mounts router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/mounts", route_get(list).post(create))
        .route(
            "/api/v1/mounts/{id}",
            route_get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/mounts/{id}/nodes",
            route_get(list_nodes).post(add_node),
        )
        .route(
            "/api/v1/mounts/{id}/nodes/{node_id}",
            axum::routing::delete(remove_node),
        )
        .route(
            "/api/v1/mounts/{id}/eggs",
            route_get(list_eggs).post(add_egg),
        )
        .route(
            "/api/v1/mounts/{id}/eggs/{egg_id}",
            axum::routing::delete(remove_egg),
        )
        .route(
            "/api/v1/mounts/{id}/servers",
            route_get(list_servers).post(add_server),
        )
        .route(
            "/api/v1/mounts/{id}/servers/{server_id}",
            axum::routing::delete(remove_server),
        )
        .route(
            "/api/v1/servers/{id}/mounts",
            route_get(list_server_mounts).post(attach_server_mount),
        )
        .route(
            "/api/v1/servers/{id}/mounts/{mount_id}",
            axum::routing::delete(detach_server_mount),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            create,
            get,
            update,
            remove,
            list_nodes,
            add_node,
            remove_node,
            list_eggs,
            add_egg,
            remove_egg,
            list_servers,
            add_server,
            remove_server,
            list_server_mounts,
            attach_server_mount,
            detach_server_mount,
        ),
        components(schemas(
            MountRequest,
            MountView,
            NodeAssociation,
            EggAssociation,
            ServerAssociation,
            MountAssociation,
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
