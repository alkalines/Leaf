//! `/api-keys`: personal, organization-owned, and administrative API key
//! management.

use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete as route_delete, get as route_get};
use axum::{Json, Router};
use domain_access::Permission;
use domain_api_keys::KeyOwner;
use http_core::{Actor, ApiError, AppState, Page, PageQuery};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, OrganizationId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What a caller posts to create an API key.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateApiKey {
    /// The operator-facing name.
    pub name: String,
    /// The permission names the key may use.
    #[serde(default)]
    pub scope: Vec<String>,
    /// The expiry, RFC 3339, when one is set.
    #[serde(default)]
    pub expires_at: Option<String>,
    /// The IP allowlist; empty means any address.
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    /// The organization that owns the key, when it is organization-owned.
    #[serde(default)]
    pub organization_id: Option<String>,
}

/// One API key as reads present it: metadata only, never the secret.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ApiKeyView {
    /// The key id.
    pub id: String,
    /// Whether the key is owned by an organization.
    pub organization_id: Option<String>,
    /// The user that owns the key, when personal.
    pub owner_id: Option<String>,
    /// Who created the key.
    pub created_by: String,
    /// The operator-facing name.
    pub name: String,
    /// The visible prefix.
    pub prefix: String,
    /// The permission scope.
    pub scope: Vec<String>,
    /// The expiry, when set.
    pub expires_at: Option<String>,
    /// The IP allowlist.
    pub allowed_ips: Vec<String>,
    /// When the key last authenticated a request, when it has.
    pub last_used_at: Option<String>,
    /// When the key was revoked, when it has been.
    pub revoked_at: Option<String>,
    /// When the key was created.
    pub created_at: String,
}

/// What creating a key returns: the metadata plus the one-time secret.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreatedApiKey {
    /// The key metadata.
    pub key: ApiKeyView,
    /// The one-time secret, shown only here.
    pub secret: String,
}

/// `GET /api-keys`: the caller's personal keys.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/api-keys",
    operation_id = "listApiKeys",
    responses((status = 200, body = http_core::PageOf<ApiKeyView>))
)]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<ApiKeyView>>, ApiError> {
    let service = keys(&state)?;
    let metadata = service
        .list(KeyOwner::User(actor.user_id))
        .await
        .map_err(ApiError::from)?;
    let views: Vec<ApiKeyView> = metadata.iter().map(view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /api-keys`: create a personal API key.
///
/// # Errors
///
/// Returns `403` when the scope exceeds the caller's own permissions and `422`
/// for a blank name, malformed allowlist entry, or past expiry.
#[utoipa::path(
    post,
    path = "/api/v1/api-keys",
    operation_id = "createApiKey",
    request_body = CreateApiKey,
    responses((status = 201, body = CreatedApiKey), (status = 403, description = "scope exceeds permissions"))
)]
pub async fn create(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateApiKey>,
) -> Result<(StatusCode, Json<CreatedApiKey>), ApiError> {
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    let service = keys(&state)?;
    let scope = parse_scope(&request.scope)?;
    let expires_at = parse_expiry(request.expires_at.as_deref())?;
    let (key, secret) = service
        .create(
            actor.user_id,
            KeyOwner::User(actor.user_id),
            request.name,
            scope,
            expires_at,
            request.allowed_ips,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(CreatedApiKey {
            key: view(&app_api_keys::ApiKeyMetadata::from(&key)),
            secret,
        }),
    ))
}

/// `DELETE /api-keys/{id}`: revoke a personal API key.
///
/// # Errors
///
/// Returns `404` for an unknown key and `403` when the caller may not manage
/// it.
#[utoipa::path(
    delete,
    path = "/api/v1/api-keys/{id}",
    operation_id = "revokeApiKey",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "revoked"), (status = 404, description = "not found"))
)]
pub async fn revoke(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let service = keys(&state)?;
    let id = parse_key(&id)?;
    let key = service
        .revoke(actor.user_id, id)
        .await
        .map_err(ApiError::from)?;
    let metadata = app_api_keys::ApiKeyMetadata::from(&key);
    if let KeyOwner::User(owner) = metadata.owner
        && owner != actor.user_id
        && !actor.allows(Permission::ApiKeyDelete)
    {
        return Err(ApiError::forbidden());
    }

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /organizations/{id}/api-keys`: an organization's keys.
///
/// # Errors
///
/// Returns `403` for a regular member and `404` for an unknown organization.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/api-keys",
    operation_id = "listOrganizationApiKeys",
    params(("id" = String, description = "The organization id")),
    responses((status = 200, body = http_core::PageOf<ApiKeyView>))
)]
pub async fn list_organization(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<PageQuery>,
) -> Result<Json<Page<ApiKeyView>>, ApiError> {
    let service = keys(&state)?;
    let organization = parse_org(&id)?;
    let members = state
        .organizations
        .list_members(actor.user_id, organization)
        .await
        .map_err(ApiError::from)?;
    let role = members
        .iter()
        .find(|member| member.user_id() == actor.user_id)
        .map(domain_organizations::Membership::role);
    if !matches!(
        role,
        Some(domain_organizations::MemberRole::Owner | domain_organizations::MemberRole::Admin)
    ) {
        return Err(ApiError::forbidden());
    }
    let metadata = service
        .list(KeyOwner::Organization(organization))
        .await
        .map_err(ApiError::from)?;
    let views: Vec<ApiKeyView> = metadata.iter().map(view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /organizations/{id}/api-keys`: create an organization-owned key.
///
/// # Errors
///
/// Returns `403` for a regular member or when the scope exceeds the caller's
/// permissions.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{id}/api-keys",
    operation_id = "createOrganizationApiKey",
    request_body = CreateApiKey,
    params(("id" = String, description = "The organization id")),
    responses((status = 201, body = CreatedApiKey), (status = 403, description = "refused"))
)]
pub async fn create_organization(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateApiKey>,
) -> Result<(StatusCode, Json<CreatedApiKey>), ApiError> {
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    let service = keys(&state)?;
    let organization = parse_org(&id)?;
    let scope = parse_scope(&request.scope)?;
    let expires_at = parse_expiry(request.expires_at.as_deref())?;
    let (key, secret) = service
        .create(
            actor.user_id,
            KeyOwner::Organization(organization),
            request.name,
            scope,
            expires_at,
            request.allowed_ips,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(CreatedApiKey {
            key: view(&app_api_keys::ApiKeyMetadata::from(&key)),
            secret,
        }),
    ))
}

/// `GET /admin/api-keys`: every API key, for administration.
///
/// # Errors
///
/// Returns `403` without `api-key list`.
#[utoipa::path(
    get,
    path = "/api/v1/admin/api-keys",
    operation_id = "adminListApiKeys",
    responses((status = 200, body = http_core::PageOf<ApiKeyView>), (status = 403, description = "refused"))
)]
pub async fn admin_list(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<ApiKeyView>>, ApiError> {
    actor.require(Permission::ApiKeyList)?;
    let service = keys(&state)?;
    let metadata = service
        .list_all(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<ApiKeyView> = metadata.iter().map(view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `DELETE /admin/api-keys/{id}`: revoke any API key, for administration.
///
/// # Errors
///
/// Returns `403` without `api-key delete` and `404` for an unknown key.
#[utoipa::path(
    delete,
    path = "/api/v1/admin/api-keys/{id}",
    operation_id = "adminRevokeApiKey",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "revoked"), (status = 404, description = "not found"))
)]
pub async fn admin_revoke(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::ApiKeyDelete)?;
    let service = keys(&state)?;
    let id = parse_key(&id)?;
    service
        .revoke(actor.user_id, id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

fn keys(state: &AppState) -> Result<&app_api_keys::ApiKeyService, ApiError> {
    state
        .api_keys
        .as_deref()
        .ok_or_else(|| ApiError::from(DomainError::unavailable("API keys are not configured")))
}

fn view(metadata: &app_api_keys::ApiKeyMetadata) -> ApiKeyView {
    let (organization_id, owner_id) = match metadata.owner {
        KeyOwner::User(id) => (None, Some(id.to_string())),
        KeyOwner::Organization(id) => (Some(id.to_string()), None),
    };

    ApiKeyView {
        id: metadata.id.to_string(),
        organization_id,
        owner_id,
        created_by: metadata.created_by.to_string(),
        name: metadata.name.clone(),
        prefix: metadata.prefix.clone(),
        scope: metadata
            .scope
            .iter()
            .map(|permission| permission.as_str().to_owned())
            .collect(),
        expires_at: metadata.expires_at.map(|at| at.to_string()),
        allowed_ips: metadata.allowed_ips.clone(),
        last_used_at: metadata.last_used_at.map(|at| at.to_string()),
        revoked_at: metadata.revoked_at.map(|at| at.to_string()),
        created_at: metadata.created_at.to_string(),
    }
}

fn parse_scope(texts: &[String]) -> Result<BTreeSet<Permission>, ApiError> {
    texts
        .iter()
        .map(|text| text.parse::<Permission>().map_err(ApiError::from))
        .collect()
}

fn parse_expiry(text: Option<&str>) -> Result<Option<jiff::Timestamp>, ApiError> {
    text.map(|value| {
        value
            .parse::<jiff::Timestamp>()
            .map_err(|_| DomainError::validation("expires_at", "malformed instant"))
            .map_err(ApiError::from)
    })
    .transpose()
}

fn parse_key(text: &str) -> Result<ApiKeyId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed api key id"))
}

fn parse_org(text: &str) -> Result<OrganizationId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed organization id"))
}

/// Build the API key router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/api-keys", route_get(list).post(create))
        .route("/api/v1/api-keys/{id}", route_delete(revoke))
        .route(
            "/api/v1/organizations/{id}/api-keys",
            route_get(list_organization).post(create_organization),
        )
        .route("/api/v1/admin/api-keys", route_get(admin_list))
        .route("/api/v1/admin/api-keys/{id}", route_delete(admin_revoke))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            create,
            revoke,
            list_organization,
            create_organization,
            admin_list,
            admin_revoke
        ),
        components(schemas(CreateApiKey, ApiKeyView, CreatedApiKey))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
