//! `/servers/{id}/subusers`: per-server subuser management.
use std::collections::BTreeSet;

use app_access::SubuserEntry;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Json, Router};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One subuser as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SubuserView {
    /// The account id.
    pub user_id: String,
    /// The account's email address.
    pub email: String,
    /// The server permissions the account holds.
    pub permissions: Vec<String>,
}

/// What an owner or manager posts to add a subuser.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddSubuser {
    /// The email address of the account to add.
    pub email: String,
    /// The server permissions to grant.
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// What a manager sends to change a subuser's permissions.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateSubuser {
    /// The replacement server permissions.
    pub permissions: Vec<String>,
}

/// The filters, sort, and page of subuser lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SubuserListQuery {
    /// Only subusers whose email contains this text, ignoring case.
    pub email: Option<String>,
    /// Sort key: `email` or `user_id`; defaults to `email`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the subuser's email.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}
/// `GET /servers/{id}/subusers`: every subuser of a server.
///
/// # Errors
///
/// Returns `404` for an unknown or invisible server and `403` without the
/// required permission.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/subusers",
    operation_id = "listSubusers",
    params(("id" = String, description = "The resource id"), SubuserListQuery),
    responses((status = 200, body = http_core::PageOf<SubuserView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<SubuserListQuery>,
) -> Result<Json<Page<SubuserView>>, ApiError> {
    let actor = access_actor(&state, actor).await?;
    let email = text_filter(query.email.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "email", &["email", "user_id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let entries = state
        .subusers
        .list(&actor, parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<SubuserView> = entries
        .iter()
        .map(view)
        .filter(|view| text_matches(&view.email, email.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "user_id" => view.user_id.clone(),
        _ => view.email.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.email.clone()),
    ))
}

/// `POST /servers/{id}/subusers`: add a subuser by email.
///
/// # Errors
///
/// Returns `403` without the required permission, `404` for an unknown or
/// invisible server, `409` for an existing subuser, and `422` for the owner's
/// email or a malformed address.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/subusers",
    operation_id = "addSubuser",
    request_body = AddSubuser,
    params(("id" = String, description = "The resource id")),
    responses((status = 201, body = SubuserView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn add(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddSubuser>,
) -> Result<(StatusCode, Json<SubuserView>), ApiError> {
    let actor = access_actor(&state, actor).await?;
    let entry = state
        .subusers
        .add(
            &actor,
            parse_server(&id)?,
            &request.email,
            &request.permissions,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&entry))))
}

/// `GET /servers/{id}/subusers/{user_id}`: one subuser.
///
/// # Errors
///
/// Returns `404` for an unknown or invisible server or subuser and `403`
/// without the required permission.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/subusers/{user_id}",
    operation_id = "getSubuser",
    params(
        ("id" = String, description = "The server id"),
        ("user_id" = String, description = "The account id")
    ),
    responses((status = 200, body = SubuserView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<Json<SubuserView>, ApiError> {
    let actor = access_actor(&state, actor).await?;
    let entry = state
        .subusers
        .get(&actor, parse_server(&id)?, parse_user(&user_id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&entry)))
}

/// `PATCH /servers/{id}/subusers/{user_id}`: change a subuser's permissions.
///
/// # Errors
///
/// Returns `403` without the required permission or when a subuser targets
/// themselves, `404` for an unknown or invisible server or subuser.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}/subusers/{user_id}",
    operation_id = "updateSubuser",
    request_body = UpdateSubuser,
    params(
        ("id" = String, description = "The server id"),
        ("user_id" = String, description = "The account id")
    ),
    responses((status = 200, body = SubuserView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn update(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
    Json(request): Json<UpdateSubuser>,
) -> Result<Json<SubuserView>, ApiError> {
    let actor = access_actor(&state, actor).await?;
    let entry = state
        .subusers
        .update(
            &actor,
            parse_server(&id)?,
            parse_user(&user_id)?,
            &request.permissions,
        )
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&entry)))
}

/// `DELETE /servers/{id}/subusers/{user_id}`: remove a subuser.
///
/// # Errors
///
/// Returns `403` without the required permission or when a subuser targets
/// themselves, `404` for an unknown or invisible server or subuser.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/subusers/{user_id}",
    operation_id = "removeSubuser",
    params(
        ("id" = String, description = "The server id"),
        ("user_id" = String, description = "The account id")
    ),
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn remove(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let actor = access_actor(&state, actor).await?;
    state
        .subusers
        .remove(&actor, parse_server(&id)?, parse_user(&user_id)?)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// Build the subuser router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/servers/{id}/subusers",
            axum::routing::get(list).post(add),
        )
        .route(
            "/api/v1/servers/{id}/subusers/{user_id}",
            axum::routing::get(get).patch(update).delete(remove),
        )
}

async fn access_actor(state: &AppState, actor: Actor) -> Result<app_access::Actor, ApiError> {
    let allowed_nodes = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;

    let memberships = state
        .organizations
        .memberships_of_user(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let organizations: BTreeSet<_> = memberships
        .into_iter()
        .map(|membership| membership.organization_id())
        .collect();

    Ok(
        app_access::Actor::new(actor.user_id, actor.permissions, allowed_nodes)
            .with_organizations(organizations)
            .with_read_only(state.settings.demo_mode())
            .with_access_token(actor.token_id),
    )
}

fn view(entry: &SubuserEntry) -> SubuserView {
    SubuserView {
        user_id: entry.subuser.user_id().to_string(),
        email: entry.email.clone(),
        permissions: entry.subuser.permissions().names(),
    }
}

fn parse_server(text: &str) -> Result<ServerId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_user(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed user id"))
}
