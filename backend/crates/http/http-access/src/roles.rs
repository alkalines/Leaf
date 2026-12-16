//! `/roles` and `/users/{id}/roles`: administrative role management.

use std::collections::BTreeSet;

use app_access::RoleChanges;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Json, Router};
use domain_access::{AdminPermission, Role, RoleId};
use http_core::{ApiError, AppState, AuthenticatedActor, Page, PageQuery, require_permission};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One role as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RoleView {
    /// The role id.
    pub id: String,
    /// The role name.
    pub name: String,
    /// The permission strings the role grants.
    pub permissions: Vec<String>,
    /// Whether the role is limited to specific nodes.
    pub restricted_to_nodes: bool,
    /// The nodes the role is limited to.
    pub node_ids: Vec<String>,
}

/// What an administrator posts to create a role.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateRole {
    /// The role name.
    pub name: String,
    /// Permission strings to grant.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Node ids the role is restricted to.
    #[serde(default)]
    pub node_ids: Vec<String>,
}

/// What an administrator changes about a role.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateRole {
    /// A new name.
    pub name: Option<String>,
    /// The replacement permission strings.
    pub permissions: Option<Vec<String>>,
    /// The replacement node restriction.
    pub node_ids: Option<Vec<String>>,
}

/// The roles to assign or remove for a user.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RoleAssignment {
    /// Role ids.
    pub roles: Vec<String>,
}

/// `GET /roles`: every role.
///
/// # Errors
///
/// Returns `403` without the `list role` permission.
#[utoipa::path(
    get,
    path = "/api/v1/roles",
    operation_id = "listRoles",
    responses((status = 200, body = http_core::PageOf<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<RoleView>>, ApiError> {
    require_permission(&actor, AdminPermission::ListRole)?;
    let roles = state.roles.list(&actor).await.map_err(ApiError::from)?;
    let views = roles.iter().map(view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /roles`: create a role.
///
/// # Errors
///
/// Returns `403` without the `create role` permission, `409` for a taken name,
/// and `422` for a blank or reserved name.
#[utoipa::path(
    post,
    path = "/api/v1/roles",
    operation_id = "createRole",
    request_body = CreateRole,
    responses((status = 201, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateRole>,
) -> Result<(StatusCode, Json<RoleView>), ApiError> {
    require_permission(&actor, AdminPermission::CreateRole)?;
    let permissions = parse_permissions(request.permissions)?;
    let node_ids = parse_nodes(request.node_ids)?;

    let role = state
        .roles
        .create(&actor, &request.name, permissions, node_ids)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&role))))
}

/// `GET /roles/{id}`: one role.
///
/// # Errors
///
/// Returns `403` without the `view role` permission and `404` for an unknown
/// role.
#[utoipa::path(
    get,
    path = "/api/v1/roles/{id}",
    operation_id = "getRole",
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RoleView>, ApiError> {
    require_permission(&actor, AdminPermission::ViewRole)?;
    let role = state
        .roles
        .get(&actor, parse_role(&id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&role)))
}

/// `PATCH /roles/{id}`: change a role.
///
/// # Errors
///
/// Returns `403` without the `update role` permission, `404` for an unknown
/// role, `409` for a taken name, and `422` for a blank, reserved, or protected
/// update.
#[utoipa::path(
    patch,
    path = "/api/v1/roles/{id}",
    operation_id = "updateRole",
    request_body = UpdateRole,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = RoleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn update(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateRole>,
) -> Result<Json<RoleView>, ApiError> {
    require_permission(&actor, AdminPermission::UpdateRole)?;

    let changes = RoleChanges {
        name: request.name,
        permissions: request.permissions.map(parse_permissions).transpose()?,
        node_ids: request.node_ids.map(parse_nodes).transpose()?,
    };

    let role = state
        .roles
        .update(&actor, parse_role(&id)?, changes)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&role)))
}

/// `DELETE /roles/{id}`: remove a role.
///
/// # Errors
///
/// Returns `403` without the `delete role` permission or for the Root Admin
/// role, `404` for an unknown role, and `409` while users still hold it.
#[utoipa::path(
    delete,
    path = "/api/v1/roles/{id}",
    operation_id = "removeRole",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "in use"))
)]
pub async fn remove(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_permission(&actor, AdminPermission::DeleteRole)?;
    state
        .roles
        .delete(&actor, parse_role(&id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /users/{id}/roles`: the roles a user holds.
///
/// # Errors
///
/// Returns `403` without the `view user` permission and `404` for an unknown
/// user.
#[utoipa::path(
    get,
    path = "/api/v1/users/{id}/roles",
    operation_id = "listUserRoles",
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = Vec<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list_user_roles(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<RoleView>>, ApiError> {
    require_permission(&actor, AdminPermission::ViewUser)?;
    let roles = state
        .roles
        .roles_for_user(&actor, parse_user(&id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(roles.iter().map(view).collect()))
}

/// `PUT /users/{id}/roles`: replace the roles a user holds.
///
/// # Errors
///
/// Returns `403` without the `update user` permission or when the Root Admin
/// role is requested, `404` for an unknown user or role, and `409` when the
/// last Root Admin would be demoted.
#[utoipa::path(
    put,
    path = "/api/v1/users/{id}/roles",
    operation_id = "replaceUserRoles",
    request_body = RoleAssignment,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = Vec<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"))
)]
pub async fn replace_user_roles(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RoleAssignment>,
) -> Result<Json<Vec<RoleView>>, ApiError> {
    require_permission(&actor, AdminPermission::UpdateUser)?;
    let role_ids = parse_role_ids(request.roles)?;

    let roles = state
        .roles
        .replace_roles(&actor, parse_user(&id)?, &role_ids)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(roles.iter().map(view).collect()))
}

/// `POST /users/{id}/roles`: add roles to a user.
///
/// # Errors
///
/// Returns `403` without the `update user` permission or when the Root Admin
/// role is requested, `404` for an unknown user or role, and `409` when a Root
/// Admin would hold another role.
#[utoipa::path(
    post,
    path = "/api/v1/users/{id}/roles",
    operation_id = "assignUserRoles",
    request_body = RoleAssignment,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = Vec<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"))
)]
pub async fn assign_user_roles(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RoleAssignment>,
) -> Result<Json<Vec<RoleView>>, ApiError> {
    require_permission(&actor, AdminPermission::UpdateUser)?;
    let role_ids = parse_role_ids(request.roles)?;

    let roles = state
        .roles
        .assign_roles(&actor, parse_user(&id)?, &role_ids)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(roles.iter().map(view).collect()))
}

/// `DELETE /users/{id}/roles`: remove roles from a user.
///
/// # Errors
///
/// Returns `403` without the `update user` permission or when a non-root
/// administrator targets a Root Admin, `404` for an unknown user, and `409`
/// when the last Root Admin would be demoted.
#[utoipa::path(
    delete,
    path = "/api/v1/users/{id}/roles",
    operation_id = "removeUserRoles",
    request_body = RoleAssignment,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = Vec<RoleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"))
)]
pub async fn remove_user_roles(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RoleAssignment>,
) -> Result<Json<Vec<RoleView>>, ApiError> {
    require_permission(&actor, AdminPermission::UpdateUser)?;
    let role_ids = parse_role_ids(request.roles)?;

    let roles = state
        .roles
        .remove_roles(&actor, parse_user(&id)?, &role_ids)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(roles.iter().map(view).collect()))
}

/// Build the role router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/roles", axum::routing::get(list).post(create))
        .route(
            "/api/v1/roles/{id}",
            axum::routing::get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/users/{id}/roles",
            axum::routing::get(list_user_roles)
                .put(replace_user_roles)
                .post(assign_user_roles)
                .delete(remove_user_roles),
        )
}

fn view(role: &Role) -> RoleView {
    RoleView {
        id: role.id().to_string(),
        name: role.name().to_owned(),
        permissions: role
            .permissions()
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect(),
        restricted_to_nodes: role.restricted_to_nodes(),
        node_ids: role.node_ids().iter().map(ToString::to_string).collect(),
    }
}

fn parse_role(text: &str) -> Result<RoleId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed role id"))
}

fn parse_user(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed user id"))
}

fn parse_permissions(names: Vec<String>) -> Result<BTreeSet<AdminPermission>, ApiError> {
    names
        .into_iter()
        .map(|name| name.parse::<AdminPermission>().map_err(ApiError::from))
        .collect()
}

fn parse_nodes(ids: Vec<String>) -> Result<BTreeSet<NodeId>, ApiError> {
    ids.into_iter()
        .map(|text| {
            text.parse::<NodeId>().map_err(|_| {
                ApiError::from(DomainError::validation("node_ids", "malformed node id"))
            })
        })
        .collect()
}

fn parse_role_ids(ids: Vec<String>) -> Result<Vec<RoleId>, ApiError> {
    ids.into_iter()
        .map(|text| {
            text.parse::<RoleId>()
                .map_err(|_| ApiError::from(DomainError::validation("roles", "malformed role id")))
        })
        .collect()
}
