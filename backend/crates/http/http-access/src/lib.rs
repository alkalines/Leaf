//! `/roles`, `/permissions`, `/server-permissions`, `/users/{id}/roles` and
//! `/servers/{id}/subusers`: access control.

pub mod catalog;
pub mod subusers;

use leaf_kernel::error::DomainError;
use std::collections::{BTreeMap, BTreeSet};

use app_access::{NewRole, RoleChanges};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::{Permission, Role};
use domain_extensions::ExtensionPointRegistry;
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::id::{NodeId, RoleId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

pub use catalog::{ServerPermissionCatalogView, ServerPermissionGroupView};
pub use subusers::{AddSubuser, SubuserView, UpdateSubuser};

/// One role as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RoleView {
    /// The role id.
    pub id: String,
    /// The role name.
    pub name: String,
    /// The permissions the role grants.
    pub permissions: Vec<String>,
    /// The nodes the role is restricted to, or `null` when unrestricted.
    pub node_ids: Option<Vec<String>>,
    /// Whether this is a built-in role.
    pub built_in: bool,
    /// How many users hold the role.
    pub assigned_users: u64,
}

/// What a caller posts to create a role.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewRoleRequest {
    /// The role name.
    pub name: String,
    /// The permissions to grant, by their canonical names.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// The nodes to restrict the role to; absent means unrestricted.
    pub node_ids: Option<Vec<String>>,
}

/// What a caller patches about a role.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct RoleUpdateRequest {
    /// A new name.
    pub name: Option<String>,
    /// Replacement granted permissions.
    pub permissions: Option<Vec<String>>,
    /// Replacement node restriction: absent leaves it unchanged, `null`
    /// lifts it, and a list restricts the role to those nodes.
    pub node_ids: Option<Option<Vec<String>>>,
}

/// What a caller posts to assign a role to a user.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AssignRoleRequest {
    /// The role to assign.
    pub role_id: String,
}

/// One resource's permissions in the catalog.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionGroupView {
    /// The resource the permissions act on.
    pub resource: String,
    /// The permission names for the resource.
    pub permissions: Vec<String>,
}

/// The permission catalog: every permission, grouped by resource.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionCatalogView {
    /// One group per managed resource.
    pub groups: Vec<PermissionGroupView>,
}

/// `GET /permissions`: the permission vocabulary, grouped by resource.
///
/// # Errors
///
/// Returns `403` without the role list permission.
#[utoipa::path(
    get,
    path = "/api/v1/permissions",
    operation_id = "listPermissions",
    responses((status = 200, body = PermissionCatalogView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_permissions(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<PermissionCatalogView>, ApiError> {
    actor.require(Permission::RoleList)?;
    Ok(Json(catalog(&state.extensions)))
}

/// The filters, sort, and page of role lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RoleListQuery {
    /// Only roles whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the role name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}
/// `GET /roles`: every role.
///
/// # Errors
///
/// Returns `403` without the role list permission.
#[utoipa::path(
    get,
    path = "/api/v1/roles",
    operation_id = "listRoles",
    params(RoleListQuery),
    responses((status = 200, body = http_core::PageOf<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_roles(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<RoleListQuery>,
) -> Result<Json<Page<RoleView>>, ApiError> {
    actor.require(Permission::RoleList)?;
    let name = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let roles = state.access.list_roles().await.map_err(ApiError::from)?;
    let mut views = Vec::with_capacity(roles.len());
    for role in &roles {
        views.push(view(&state, role).await?);
    }
    let mut views: Vec<RoleView> = views
        .into_iter()
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.name.clone()),
    ))
}

/// `POST /roles`: create a role.
///
/// # Errors
///
/// Returns `403` without the role create permission or when granting Root
/// Admin, `409` for a taken name, and `422` for an unknown permission.
#[utoipa::path(
    post,
    path = "/api/v1/roles",
    operation_id = "createRole",
    request_body = NewRoleRequest,
    responses((status = 201, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "name taken"), (status = 422, description = "unknown permission"))
)]
pub async fn create_role(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<NewRoleRequest>,
) -> Result<(StatusCode, Json<RoleView>), ApiError> {
    actor.require(Permission::RoleCreate)?;
    let (permissions, extension_permissions) =
        parse_permissions(&request.permissions, &state.extensions)?;
    let role = state
        .access
        .create_role(
            actor.audit(),
            NewRole {
                name: request.name,
                permissions,
                extension_permissions,
                node_ids: parse_optional_node_ids(request.node_ids.as_deref())?,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(view(&state, &role).await?)))
}

/// `GET /roles/{id}`: one role.
///
/// # Errors
///
/// Returns `403` without the role view permission and `404` when absent.
#[utoipa::path(
    get,
    path = "/api/v1/roles/{id}",
    operation_id = "getRole",
    responses((status = 200, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "no such role"))
)]
pub async fn get_role(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RoleView>, ApiError> {
    actor.require(Permission::RoleView)?;
    let role = state
        .access
        .get_role(parse_role_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&state, &role).await?))
}

/// `PATCH /roles/{id}`: change a role.
///
/// # Errors
///
/// Returns `403` without the role update permission, when renaming the
/// Root Admin role, or when granting Root Admin; `404` when absent; `409`
/// for a taken name; and `422` for an unknown permission.
#[utoipa::path(
    patch,
    path = "/api/v1/roles/{id}",
    operation_id = "updateRole",
    request_body = RoleUpdateRequest,
    responses((status = 200, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "no such role"), (status = 409, description = "name taken"), (status = 422, description = "unknown permission"))
)]
pub async fn update_role(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RoleUpdateRequest>,
) -> Result<Json<RoleView>, ApiError> {
    actor.require(Permission::RoleUpdate)?;
    let parsed = match &request.permissions {
        Some(texts) => Some(parse_permissions(texts, &state.extensions)?),
        None => None,
    };
    let node_ids = match &request.node_ids {
        Some(Some(texts)) => Some(Some(parse_node_ids(texts)?)),
        Some(None) => Some(None),
        None => None,
    };
    let role = state
        .access
        .update_role(
            actor.audit(),
            parse_role_id(&id)?,
            RoleChanges {
                name: request.name,
                permissions: parsed.as_ref().map(|(core, _)| core.clone()),
                extension_permissions: parsed.map(|(_, extension)| extension),
                node_ids,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&state, &role).await?))
}

/// `DELETE /roles/{id}`: remove a role.
///
/// # Errors
///
/// Returns `403` without the role delete permission or for the Root Admin
/// role, `404` when absent, and `409` while still assigned to a user.
#[utoipa::path(
    delete,
    path = "/api/v1/roles/{id}",
    operation_id = "deleteRole",
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "no such role"), (status = 409, description = "still assigned"))
)]
pub async fn delete_role(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::RoleDelete)?;
    state
        .access
        .delete_role(actor.audit(), parse_role_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/{id}/roles`: assign a role to a user.
///
/// # Errors
///
/// Returns `403` without the role assign permission or when assigning the
/// Root Admin role, and `404` when the user or role does not exist.
#[utoipa::path(
    post,
    path = "/api/v1/users/{id}/roles",
    operation_id = "assignRole",
    request_body = AssignRoleRequest,
    responses((status = 204, description = "assigned"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "no such user or role"))
)]
pub async fn assign_role(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AssignRoleRequest>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::RoleAssign)?;
    state
        .access
        .assign_role(
            actor.audit(),
            parse_user_id(&id)?,
            parse_role_id(&request.role_id)?,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /users/{id}/roles/{role_id}`: remove a role from a user.
///
/// # Errors
///
/// Returns `403` without the role assign permission or when demoting the
/// last Root Admin, and `404` when the user or role does not exist.
#[utoipa::path(
    delete,
    path = "/api/v1/users/{id}/roles/{role_id}",
    operation_id = "unassignRole",
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "no such user or role"))
)]
pub async fn unassign_role(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, role_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::RoleAssign)?;
    state
        .access
        .unassign_role(actor.audit(), parse_user_id(&id)?, parse_role_id(&role_id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Build the access router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/permissions", route_get(list_permissions))
        .route("/api/v1/roles", route_get(list_roles).post(create_role))
        .route(
            "/api/v1/roles/{id}",
            route_get(get_role).patch(update_role).delete(delete_role),
        )
        .route("/api/v1/users/{id}/roles", route_post(assign_role))
        .route(
            "/api/v1/users/{id}/roles/{role_id}",
            axum::routing::delete(unassign_role),
        )
        .merge(subusers::router())
        .merge(catalog::router())
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_permissions,
            list_roles,
            create_role,
            get_role,
            update_role,
            delete_role,
            assign_role,
            unassign_role,
            subusers::list,
            subusers::add,
            subusers::get,
            subusers::update,
            subusers::remove,
            catalog::catalog
        ),
        components(schemas(
            RoleView,
            NewRoleRequest,
            RoleUpdateRequest,
            AssignRoleRequest,
            PermissionGroupView,
            PermissionCatalogView,
            SubuserView,
            AddSubuser,
            UpdateSubuser,
            ServerPermissionGroupView,
            ServerPermissionCatalogView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}

/// Render one role for the API.
async fn view(state: &AppState, role: &Role) -> Result<RoleView, ApiError> {
    let assigned_users = state
        .access
        .assignment_count(role.id())
        .await
        .map_err(ApiError::from)?;

    Ok(RoleView {
        id: role.id().to_string(),
        name: role.name().to_owned(),
        permissions: role.permission_names(),
        node_ids: role
            .node_ids()
            .map(|nodes| nodes.iter().map(ToString::to_string).collect()),
        built_in: role.is_built_in(),
        assigned_users,
    })
}

/// The catalog: every permission, grouped by its leading token.
fn catalog(extensions: &ExtensionPointRegistry) -> PermissionCatalogView {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for permission in Permission::ALL {
        grouped
            .entry(permission.action().to_owned())
            .or_default()
            .push(permission.as_str().to_owned());
    }
    for permission in extensions.role_permissions() {
        let group = permission
            .name
            .split_once(' ')
            .map_or(permission.name.as_str(), |(first, _)| first)
            .to_owned();
        grouped.entry(group).or_default().push(permission.name);
    }

    PermissionCatalogView {
        groups: grouped
            .into_iter()
            .map(|(resource, permissions)| PermissionGroupView {
                resource,
                permissions,
            })
            .collect(),
    }
}

/// Parse permission names: built-in permissions plus registered extension
/// role permissions; any other name is a validation failure.
///
/// # Errors
///
/// Returns `422` from the domain error mapping for an unknown permission.
fn parse_permissions(
    texts: &[String],
    extensions: &ExtensionPointRegistry,
) -> Result<(BTreeSet<Permission>, BTreeSet<String>), ApiError> {
    let registered: BTreeSet<String> = extensions
        .role_permissions()
        .into_iter()
        .map(|permission| permission.name)
        .collect();
    let mut core = BTreeSet::new();
    let mut extension = BTreeSet::new();
    for text in texts {
        let name = text.trim();
        if let Ok(permission) = name.parse::<Permission>() {
            core.insert(permission);
        } else if registered.contains(name) {
            extension.insert(name.to_owned());
        } else {
            return Err(DomainError::validation("permission", format!("unknown `{text}`")).into());
        }
    }
    Ok((core, extension))
}

/// Parse node ids from an optional restriction.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_optional_node_ids(texts: Option<&[String]>) -> Result<Option<BTreeSet<NodeId>>, ApiError> {
    texts.map(parse_node_ids).transpose()
}

/// Parse node ids.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_node_ids(texts: &[String]) -> Result<BTreeSet<NodeId>, ApiError> {
    texts.iter().map(|text| parse_node_id(text)).collect()
}

/// Parse a user id path segment.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_user_id(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed id"))
}

/// Parse a role id path segment.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_role_id(text: &str) -> Result<RoleId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed id"))
}

/// Parse a node id.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_node_id(text: &str) -> Result<NodeId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed id"))
}
