//! `/sso`, `/passkeys`, `/invitations/discovery` and `/handoff`: external
//! identity providers, identity linking, signed session handoff, and passkeys.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete as route_delete, get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_sso::{IdentityProvider, LinkedIdentity, PasskeyCredential, ProviderKind};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SESSION_DEVICE_KEY, SESSION_USER_KEY,
    SearchPageQuery, SortDirection, resolve_sort, sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId, PasskeyId, UserId};
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::{IntoParams, ToSchema};

/// The filters, sort, and page of extension OAuth provider lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OAuthProviderQuery {
    /// Only providers whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `label`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the provider name or label.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of sign-in provider lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SignInProviderQuery {
    /// Only providers whose kind contains this text, ignoring case.
    pub kind: Option<String>,
    /// Only providers whose slug contains this text, ignoring case.
    pub provider_id: Option<String>,
    /// Sort key: `provider_id`, `kind`, or `id`; defaults to `provider_id`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the provider label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of linked identity lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct IdentityListQuery {
    /// Only identities whose provider slug contains this text, ignoring case.
    pub provider_id: Option<String>,
    /// Only identities whose subject contains this text, ignoring case.
    pub subject: Option<String>,
    /// Sort key: `provider_id` or `subject`; defaults to `provider_id`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the identity label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of passkey lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PasskeyListQuery {
    /// Only passkeys whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `created_at`, `name`, or `id`; defaults to `created_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the passkey name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters and page of the administration provider list.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ProviderListQuery {
    /// Only panel-wide providers when true, or organization-scoped providers when false.
    pub panel: Option<bool>,
    /// Only providers scoped to this organization.
    pub organization_id: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the provider slug or kind.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// What an administrator posts to save a provider configuration.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ProviderRequest {
    /// The protocol: `oidc`, `social`, or `organization`.
    pub kind: String,
    /// The stable slug callers address it by.
    pub provider_id: String,
    /// The issuer URL (OIDC kinds).
    #[serde(default)]
    pub issuer: Option<String>,
    /// The client id.
    pub client_id: String,
    /// The client secret.
    pub client_secret: String,
    /// The scopes to request.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// The redirect URI registered with the provider.
    pub callback_url: String,
    /// Whether to turn it on; enabling validates the required fields.
    #[serde(default)]
    pub enabled: bool,
    /// The organization scope, when this provider belongs to one.
    #[serde(default)]
    pub organization_id: Option<String>,
}

/// One provider configuration as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProviderView {
    /// The provider id.
    pub id: String,
    /// `oidc`, `social`, or `organization`.
    pub kind: String,
    /// The stable slug.
    pub provider_id: String,
    /// The issuer URL, when set.
    pub issuer: Option<String>,
    /// The client id.
    pub client_id: String,
    /// The scopes requested.
    pub scopes: Vec<String>,
    /// The registered callback URL.
    pub callback_url: String,
    /// Whether the provider is enabled.
    pub enabled: bool,
    /// The organization it belongs to, when organization-scoped.
    pub organization_id: Option<String>,
}

/// What an administrator posts to toggle a provider.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ProviderToggle {
    /// Whether to enable the provider.
    pub enabled: bool,
}

/// What a caller posts to start an external sign-in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AuthorizeRequest {
    /// The provider id.
    pub provider_id: String,
    /// The OAuth state value.
    #[serde(default)]
    pub state: Option<String>,
}

/// The redirect URL for an external sign-in.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RedirectView {
    /// The authorize URL to send the browser to.
    pub authorize_url: String,
}

/// What a caller posts to complete an external sign-in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CallbackRequest {
    /// The provider id.
    pub provider_id: String,
    /// The authorization code from the provider.
    pub code: String,
}

/// What an unauthenticated visitor posts for email-first SSO discovery.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DiscoverRequest {
    /// The address to discover SSO for.
    pub email: String,
}

/// Where email-first discovery sends a sign-in attempt.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DiscoveryView {
    /// The provider id, when the organization has SSO.
    pub provider_id: Option<String>,
    /// The organization id, when SSO applies.
    pub organization_id: Option<String>,
    /// The authorize URL to redirect to, when SSO applies.
    pub authorize_url: Option<String>,
}

/// What a caller posts to link an external identity.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LinkRequest {
    /// The provider slug.
    pub provider_id: String,
    /// The provider subject identifier.
    pub subject: String,
    /// The provider-reported email, when known.
    #[serde(default)]
    pub email: Option<String>,
}

/// One linked identity as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkedIdentityView {
    /// The provider slug.
    pub provider_id: String,
    /// The provider subject identifier.
    pub subject: String,
    /// The provider-reported email, when known.
    pub email: Option<String>,
}

/// What a caller posts to issue a handoff token.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct HandoffIssue {
    /// The user to issue the token for.
    pub user_id: String,
}

/// A signed, expiring handoff token.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HandoffView {
    /// The token.
    pub token: String,
}

/// What a caller posts to redeem a handoff token.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct HandoffRedeem {
    /// The signed token.
    pub token: String,
}

/// What a caller posts to start passkey registration.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasskeyStart {
    /// The operator-facing passkey name.
    pub name: String,
}

/// What a caller posts to finish passkey registration.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasskeyFinishRegistration {
    /// The challenge id from the start call.
    pub challenge_id: String,
    /// The ceremony response JSON from the browser.
    pub response: serde_json::Value,
    /// The operator-facing passkey name.
    pub name: String,
}

/// What a caller posts to start passkey sign-in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasskeySignInStart {
    /// The email or username.
    pub identifier: String,
}

/// What a caller posts to finish passkey sign-in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasskeySignInFinish {
    /// The challenge id from the start call.
    pub challenge_id: String,
    /// The ceremony response JSON from the browser.
    pub response: serde_json::Value,
}

/// A passkey ceremony challenge.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ChallengeView {
    /// The opaque challenge id.
    pub challenge_id: String,
    /// The ceremony challenge JSON for the browser.
    pub challenge_json: String,
}

/// One passkey as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PasskeyView {
    /// The passkey id.
    pub id: String,
    /// The operator-facing name.
    pub name: String,
    /// When it was registered.
    pub created_at: String,
}

/// An OAuth provider an extension contributes to the provider catalog.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OAuthProviderView {
    /// The provider slug.
    pub name: String,
    /// The human label.
    pub label: String,
}

/// `GET /sso/oauth-providers`: OAuth providers contributed by enabled
/// extensions.
///
/// # Errors
///
/// Returns `403` without `sso list`.
#[utoipa::path(
    get,
    path = "/api/v1/sso/oauth-providers",
    operation_id = "listSsoOAuthProviders",
    params(OAuthProviderQuery),
    responses((status = 200, body = http_core::PageOf<OAuthProviderView>), (status = 403, description = "refused"))
)]
pub async fn list_oauth_providers(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<OAuthProviderQuery>,
) -> Result<Json<Page<OAuthProviderView>>, ApiError> {
    actor.require(Permission::SsoList)?;
    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "label"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut providers: Vec<OAuthProviderView> = state
        .sso
        .oauth_providers()
        .into_iter()
        .map(|provider| OAuthProviderView {
            name: provider.name,
            label: provider.label,
        })
        .filter(|view| text_matches(&view.name, filter.as_deref()))
        .collect();
    sort_strings(&mut providers, direction, |view| match sort {
        "label" => view.label.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(providers, |view| {
        format!("{} {}", view.name, view.label)
    })))
}

/// `GET /sso/providers`: every provider configuration, for administration.
///
/// # Errors
///
/// Returns `403` without `sso list`.
#[utoipa::path(
    get,
    path = "/api/v1/sso/providers",
    operation_id = "listSsoProviders",
    params(ProviderListQuery),
    responses((status = 200, body = http_core::PageOf<ProviderView>), (status = 403, description = "refused"))
)]
pub async fn list_providers(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<ProviderListQuery>,
) -> Result<Json<Page<ProviderView>>, ApiError> {
    actor.require(Permission::SsoList)?;
    let organization = match query.organization_id.as_deref() {
        Some(text) => Some(
            text.parse::<OrganizationId>()
                .map_err(|_| ApiError::bad_request("malformed organization id"))?
                .to_string(),
        ),
        None => None,
    };
    let providers = state.sso.list_providers().await.map_err(ApiError::from)?;
    let views: Vec<ProviderView> = providers
        .iter()
        .map(provider_view)
        .filter(|view| {
            query
                .panel
                .is_none_or(|panel| view.organization_id.is_none() == panel)
        })
        .filter(|view| {
            organization
                .as_deref()
                .is_none_or(|organization| view.organization_id.as_deref() == Some(organization))
        })
        .collect();
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );

    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.provider_id, view.kind)
    })))
}

/// `POST /sso/providers`: create a provider configuration.
///
/// # Errors
///
/// Returns `403` without `sso create`, `422` when enabling an incomplete
/// provider, and `409` for a taken slug.
#[utoipa::path(
    post,
    path = "/api/v1/sso/providers",
    operation_id = "createSsoProvider",
    request_body = ProviderRequest,
    responses((status = 201, body = ProviderView), (status = 422, description = "incomplete configuration"))
)]
pub async fn create_provider(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<ProviderRequest>,
) -> Result<(StatusCode, Json<ProviderView>), ApiError> {
    actor.require(Permission::SsoCreate)?;
    let provider = state
        .sso
        .save_provider(provider_input(None, request)?)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(provider_view(&provider))))
}

/// `PATCH /sso/providers/{id}`: change a provider configuration.
///
/// # Errors
///
/// Returns `403` without `sso update`, `404` for an unknown provider, and
/// `422` when enabling an incomplete provider.
#[utoipa::path(
    patch,
    path = "/api/v1/sso/providers/{id}",
    operation_id = "updateSsoProvider",
    request_body = ProviderRequest,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = ProviderView), (status = 422, description = "incomplete configuration"))
)]
pub async fn update_provider(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ProviderRequest>,
) -> Result<Json<ProviderView>, ApiError> {
    actor.require(Permission::SsoUpdate)?;
    let id = parse_provider(&id)?;
    let provider = state
        .sso
        .save_provider(provider_input(Some(id), request)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(provider_view(&provider)))
}

/// `DELETE /sso/providers/{id}`: remove a provider configuration.
///
/// # Errors
///
/// Returns `403` without `sso delete`.
#[utoipa::path(
    delete,
    path = "/api/v1/sso/providers/{id}",
    operation_id = "deleteSsoProvider",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"))
)]
pub async fn delete_provider(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::SsoDelete)?;
    let id = parse_provider(&id)?;
    state
        .sso
        .delete_provider(id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sso/providers/{id}/enablement`: turn a provider on or off.
///
/// # Errors
///
/// Returns `403` without `sso update`, `404` for an unknown provider, and
/// `422` when enabling an incomplete provider.
#[utoipa::path(
    post,
    path = "/api/v1/sso/providers/{id}/enablement",
    operation_id = "setSsoProviderEnabled",
    request_body = ProviderToggle,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = ProviderView), (status = 422, description = "incomplete configuration"))
)]
pub async fn toggle_provider(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ProviderToggle>,
) -> Result<Json<ProviderView>, ApiError> {
    actor.require(Permission::SsoUpdate)?;
    let id = parse_provider(&id)?;
    let provider = state
        .sso
        .set_provider_enabled(id, request.enabled)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(provider_view(&provider)))
}

/// `GET /sso/sign-in-providers`: the enabled providers offered on the
/// sign-in view.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/sso/sign-in-providers",
    operation_id = "listSignInProviders",
    params(SignInProviderQuery),
    responses((status = 200, body = http_core::PageOf<ProviderView>))
)]
pub async fn sign_in_providers(
    State(state): State<AppState>,
    Query(query): Query<SignInProviderQuery>,
) -> Result<Json<Page<ProviderView>>, ApiError> {
    let kind = text_filter(query.kind.as_deref());
    let provider_id = text_filter(query.provider_id.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "provider_id",
        &["provider_id", "kind", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let providers = state
        .sso
        .list_sign_in_providers()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ProviderView> = providers
        .iter()
        .map(provider_view)
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .filter(|view| text_matches(&view.provider_id, provider_id.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "kind" => view.kind.clone(),
        "id" => view.id.clone(),
        _ => view.provider_id.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.provider_id, view.kind)
    })))
}

/// `POST /sso/discovery`: email-first SSO discovery.
///
/// # Errors
///
/// Returns `422` for a malformed email.
#[utoipa::path(
    post,
    path = "/api/v1/sso/discovery",
    operation_id = "discoverSso",
    request_body = DiscoverRequest,
    responses((status = 200, body = DiscoveryView))
)]
pub async fn discover(
    State(state): State<AppState>,
    Json(request): Json<DiscoverRequest>,
) -> Result<Json<DiscoveryView>, ApiError> {
    let redirect = state
        .sso
        .discover(&request.email)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(match redirect {
        Some(redirect) => DiscoveryView {
            provider_id: Some(redirect.provider_id.to_string()),
            organization_id: Some(redirect.organization_id.to_string()),
            authorize_url: Some(redirect.authorize_url),
        },
        None => DiscoveryView {
            provider_id: None,
            organization_id: None,
            authorize_url: None,
        },
    }))
}

/// `POST /sso/authorizations`: start an OIDC or social sign-in.
///
/// # Errors
///
/// Returns `404` for an unknown or disabled provider and `422` for an
/// incomplete provider.
#[utoipa::path(
    post,
    path = "/api/v1/sso/authorizations",
    operation_id = "startSsoSignIn",
    request_body = AuthorizeRequest,
    responses((status = 200, body = RedirectView), (status = 404, description = "provider unavailable"))
)]
pub async fn authorize(
    State(state): State<AppState>,
    Json(request): Json<AuthorizeRequest>,
) -> Result<Json<RedirectView>, ApiError> {
    let id = parse_provider(&request.provider_id)?;
    let provider = state
        .sso
        .get_provider(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| DomainError::not_found("identity provider"))?;
    let state_value = request.state.unwrap_or_default();
    let authorize_url = match provider.kind() {
        ProviderKind::Social => state
            .sso
            .social_authorize_url(id, &state_value)
            .await
            .map_err(ApiError::from)?,
        ProviderKind::Oidc | ProviderKind::Organization => state
            .sso
            .oidc_authorize_url(id, &state_value)
            .await
            .map_err(ApiError::from)?,
    };

    Ok(Json(RedirectView { authorize_url }))
}

/// `POST /sso/callbacks`: complete an OIDC or social sign-in and start a
/// panel session.
///
/// # Errors
///
/// Returns `401` for a refused assertion or wrong credentials.
#[utoipa::path(
    post,
    path = "/api/v1/sso/callbacks",
    operation_id = "completeSsoSignIn",
    request_body = CallbackRequest,
    responses((status = 200, description = "signed in"), (status = 401, description = "refused"))
)]
pub async fn callback(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<CallbackRequest>,
) -> Result<StatusCode, ApiError> {
    let id = parse_provider(&request.provider_id)?;
    let provider = state
        .sso
        .get_provider(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| DomainError::not_found("identity provider"))?;
    let user = match provider.kind() {
        ProviderKind::Social => state
            .sso
            .sign_in_with_social(id, &request.code)
            .await
            .map_err(map_sso_error)?,
        ProviderKind::Oidc | ProviderKind::Organization => state
            .sso
            .sign_in_with_oidc(id, &request.code)
            .await
            .map_err(map_sso_error)?,
    };
    start_session(&state, &session, &headers, &user).await?;

    Ok(StatusCode::OK)
}

/// `GET /sso/identities`: the caller's linked external identities.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/sso/identities",
    operation_id = "listLinkedIdentities",
    params(IdentityListQuery),
    responses((status = 200, body = http_core::PageOf<LinkedIdentityView>))
)]
pub async fn list_identities(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<IdentityListQuery>,
) -> Result<Json<Page<LinkedIdentityView>>, ApiError> {
    let provider = text_filter(query.provider_id.as_deref());
    let subject = text_filter(query.subject.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "provider_id",
        &["provider_id", "subject"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let identities = state
        .sso
        .list_linked_identities(user.id)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<LinkedIdentityView> = identities
        .iter()
        .map(identity_view)
        .filter(|view| text_matches(&view.provider_id, provider.as_deref()))
        .filter(|view| text_matches(&view.subject, subject.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "subject" => view.subject.clone(),
        _ => view.provider_id.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.provider_id, view.subject)
    })))
}

/// `POST /sso/identities`: link an external identity to the caller's account.
///
/// # Errors
///
/// Returns `409` when the identity is already linked to another account.
#[utoipa::path(
    post,
    path = "/api/v1/sso/identities",
    operation_id = "linkIdentity",
    request_body = LinkRequest,
    responses((status = 201, body = LinkedIdentityView), (status = 409, description = "already linked"))
)]
pub async fn link_identity(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<LinkRequest>,
) -> Result<(StatusCode, Json<LinkedIdentityView>), ApiError> {
    let assertion = app_sso::ports::VerifiedAssertion {
        subject: request.subject,
        email: request.email,
    };
    let link = state
        .sso
        .link_identity(user.id, &request.provider_id, assertion)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(identity_view(&link))))
}

/// `DELETE /sso/identities/{subject}`: unlink an external identity.
///
/// # Errors
///
/// Returns `409` when unlinking would remove the only login method.
#[utoipa::path(
    delete,
    path = "/api/v1/sso/identities/{subject}",
    operation_id = "unlinkIdentity",
    params(("subject" = String, description = "The provider subject")),
    responses((status = 204, description = "unlinked"), (status = 409, description = "only login method"))
)]
pub async fn unlink_identity(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(subject): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .sso
        .unlink_identity(user.id, &subject)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sso/handoffs`: issue a signed, expiring handoff token.
///
/// # Errors
///
/// Returns `403` without `user update` and `404` for an unknown user.
#[utoipa::path(
    post,
    path = "/api/v1/sso/handoffs",
    operation_id = "issueHandoff",
    request_body = HandoffIssue,
    responses((status = 201, body = HandoffView), (status = 403, description = "refused"))
)]
pub async fn issue_handoff(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<HandoffIssue>,
) -> Result<(StatusCode, Json<HandoffView>), ApiError> {
    actor.require(Permission::UserUpdate)?;
    let target: UserId = request
        .user_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed user id"))?;
    let token = state
        .sso
        .issue_handoff(target)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(HandoffView { token })))
}

/// `POST /sso/handoffs/redemption`: redeem a handoff token and start a panel
/// session.
///
/// # Errors
///
/// Returns `401` for a forged or expired token.
#[utoipa::path(
    post,
    path = "/api/v1/sso/handoffs/redemption",
    operation_id = "redeemHandoff",
    request_body = HandoffRedeem,
    responses((status = 200, description = "signed in"), (status = 401, description = "forged or expired"))
)]
pub async fn redeem_handoff(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<HandoffRedeem>,
) -> Result<StatusCode, ApiError> {
    let (user, _) = state
        .sso
        .redeem_handoff(&request.token)
        .await
        .map_err(|_| ApiError::unauthorized())?;
    start_session(&state, &session, &headers, &user).await?;

    Ok(StatusCode::OK)
}

/// `GET /passkeys`: the caller's registered passkeys.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/passkeys",
    operation_id = "listPasskeys",
    params(PasskeyListQuery),
    responses((status = 200, body = http_core::PageOf<PasskeyView>))
)]
pub async fn list_passkeys(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<PasskeyListQuery>,
) -> Result<Json<Page<PasskeyView>>, ApiError> {
    let name = text_filter(query.name.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "created_at",
        &["created_at", "name", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let passkeys = state
        .sso
        .list_passkeys(user.id)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<PasskeyView> = passkeys
        .iter()
        .map(passkey_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "name" => view.name.clone(),
        "id" => view.id.clone(),
        _ => view.created_at.clone(),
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

/// `POST /passkeys/registrations`: start passkey registration.
///
/// # Errors
///
/// Returns `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/passkeys/registrations",
    operation_id = "startPasskeyRegistration",
    request_body = PasskeyStart,
    responses((status = 200, body = ChallengeView))
)]
pub async fn start_passkey_registration(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<PasskeyStart>,
) -> Result<Json<ChallengeView>, ApiError> {
    let challenge = state
        .sso
        .start_passkey_registration(user.id, &request.name)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ChallengeView {
        challenge_id: challenge.challenge_id,
        challenge_json: challenge.challenge_json,
    }))
}

/// `PUT /passkeys/registrations`: finish passkey registration.
///
/// # Errors
///
/// Returns `403` for an invalid challenge or response.
#[utoipa::path(
    put,
    path = "/api/v1/passkeys/registrations",
    operation_id = "finishPasskeyRegistration",
    request_body = PasskeyFinishRegistration,
    responses((status = 201, body = PasskeyView), (status = 403, description = "invalid challenge"))
)]
pub async fn finish_passkey_registration(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<PasskeyFinishRegistration>,
) -> Result<(StatusCode, Json<PasskeyView>), ApiError> {
    let response = request.response.to_string();
    let passkey = state
        .sso
        .finish_passkey_registration(user.id, &request.challenge_id, &response, &request.name)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(passkey_view(&passkey))))
}

/// `POST /passkeys/authorizations`: start passkey sign-in.
///
/// # Errors
///
/// Returns `404` when the identifier has no registered passkey.
#[utoipa::path(
    post,
    path = "/api/v1/passkeys/authorizations",
    operation_id = "startPasskeySignIn",
    request_body = PasskeySignInStart,
    responses((status = 200, body = ChallengeView), (status = 404, description = "no passkey"))
)]
pub async fn start_passkey_sign_in(
    State(state): State<AppState>,
    Json(request): Json<PasskeySignInStart>,
) -> Result<Json<ChallengeView>, ApiError> {
    let challenge = state
        .sso
        .start_passkey_sign_in(&request.identifier)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ChallengeView {
        challenge_id: challenge.challenge_id,
        challenge_json: challenge.challenge_json,
    }))
}

/// `POST /passkeys/authorizations/verifications`: finish passkey sign-in and
/// start a panel session.
///
/// # Errors
///
/// Returns `403` for an invalid challenge or response.
#[utoipa::path(
    post,
    path = "/api/v1/passkeys/authorizations/verifications",
    operation_id = "finishPasskeySignIn",
    request_body = PasskeySignInFinish,
    responses((status = 200, description = "signed in"), (status = 403, description = "refused"))
)]
pub async fn finish_passkey_sign_in(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<PasskeySignInFinish>,
) -> Result<StatusCode, ApiError> {
    let response = request.response.to_string();
    let user = state
        .sso
        .finish_passkey_sign_in(&request.challenge_id, &response)
        .await
        .map_err(ApiError::from)?;
    start_session(&state, &session, &headers, &user).await?;

    Ok(StatusCode::OK)
}

/// `DELETE /passkeys/{id}`: remove a passkey.
///
/// # Errors
///
/// Returns `409` when removing it would leave no login method.
#[utoipa::path(
    delete,
    path = "/api/v1/passkeys/{id}",
    operation_id = "removePasskey",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"), (status = 409, description = "last login method"))
)]
pub async fn remove_passkey(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: PasskeyId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed passkey id"))?;
    state
        .sso
        .remove_passkey(user.id, id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

fn provider_input(
    id: Option<IdentityProviderId>,
    request: ProviderRequest,
) -> Result<app_sso::ProviderInput, ApiError> {
    let kind = match request.kind.as_str() {
        "oidc" => ProviderKind::Oidc,
        "social" => ProviderKind::Social,
        "organization" => ProviderKind::Organization,
        other => {
            return Err(DomainError::validation(
                "kind",
                format!("unknown provider kind `{other}`"),
            )
            .into());
        }
    };
    let organization_id = request
        .organization_id
        .as_deref()
        .map(parse_organization)
        .transpose()?;

    Ok(app_sso::ProviderInput {
        id,
        kind,
        provider_id: request.provider_id,
        issuer: request.issuer,
        client_id: request.client_id,
        client_secret: request.client_secret,
        scopes: request.scopes,
        callback_url: request.callback_url,
        enabled: request.enabled,
        organization_id,
    })
}

fn provider_view(provider: &IdentityProvider) -> ProviderView {
    ProviderView {
        id: provider.id().to_string(),
        kind: match provider.kind() {
            ProviderKind::Oidc => "oidc",
            ProviderKind::Social => "social",
            ProviderKind::Organization => "organization",
        }
        .to_owned(),
        provider_id: provider.provider_id().to_owned(),
        issuer: provider.issuer().map(ToOwned::to_owned),
        client_id: provider.client_id().to_owned(),
        scopes: provider.scopes().to_vec(),
        callback_url: provider.callback_url().to_owned(),
        enabled: provider.enabled(),
        organization_id: provider.organization_id().map(|id| id.to_string()),
    }
}

fn identity_view(link: &LinkedIdentity) -> LinkedIdentityView {
    LinkedIdentityView {
        provider_id: link.provider_id().to_owned(),
        subject: link.subject().to_owned(),
        email: link.email().map(ToOwned::to_owned),
    }
}

fn passkey_view(passkey: &PasskeyCredential) -> PasskeyView {
    PasskeyView {
        id: passkey.id().to_string(),
        name: passkey.name().to_owned(),
        created_at: passkey.created_at().to_string(),
    }
}

fn parse_provider(text: &str) -> Result<IdentityProviderId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed provider id"))
}

fn parse_organization(text: &str) -> Result<OrganizationId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed organization id"))
}

fn map_sso_error(error: DomainError) -> ApiError {
    match error {
        DomainError::Forbidden => ApiError::sign_in_failed(),
        other => ApiError::from(other),
    }
}

/// Start a tracked device session and store it in the tower session.
async fn start_session(
    state: &AppState,
    session: &Session,
    headers: &HeaderMap,
    user: &domain_users::User,
) -> Result<(), ApiError> {
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let name = user_agent.as_deref().map_or_else(
        || "Unknown device".to_owned(),
        |agent| agent.chars().take(48).collect(),
    );

    let device = state
        .session_service
        .start(app_auth::SessionStart {
            user_id: user.id(),
            name,
            ip,
            user_agent,
            remember_me: true,
        })
        .await
        .map_err(ApiError::from)?;

    session
        .insert(SESSION_USER_KEY, user.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(SESSION_DEVICE_KEY, device.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;

    Ok(())
}

/// Build the SSO router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/sso/providers",
            route_get(list_providers).post(create_provider),
        )
        .route(
            "/api/v1/sso/providers/{id}",
            route_get(get_provider)
                .patch(update_provider)
                .delete(delete_provider),
        )
        .route(
            "/api/v1/sso/providers/{id}/enablement",
            route_post(toggle_provider),
        )
        .route(
            "/api/v1/sso/oauth-providers",
            route_get(list_oauth_providers),
        )
        .route(
            "/api/v1/sso/sign-in-providers",
            route_get(sign_in_providers),
        )
        .route("/api/v1/sso/discovery", route_post(discover))
        .route("/api/v1/sso/authorizations", route_post(authorize))
        .route("/api/v1/sso/callbacks", route_post(callback))
        .route(
            "/api/v1/sso/identities",
            route_get(list_identities).post(link_identity),
        )
        .route(
            "/api/v1/sso/identities/{subject}",
            route_delete(unlink_identity),
        )
        .route("/api/v1/sso/handoffs", route_post(issue_handoff))
        .route(
            "/api/v1/sso/handoffs/redemption",
            route_post(redeem_handoff),
        )
        .route("/api/v1/passkeys", route_get(list_passkeys))
        .route(
            "/api/v1/passkeys/registrations",
            route_post(start_passkey_registration).put(finish_passkey_registration),
        )
        .route(
            "/api/v1/passkeys/authorizations",
            route_post(start_passkey_sign_in),
        )
        .route(
            "/api/v1/passkeys/authorizations/verifications",
            route_post(finish_passkey_sign_in),
        )
        .route("/api/v1/passkeys/{id}", route_delete(remove_passkey))
}

/// `GET /sso/providers/{id}`: one provider configuration.
///
/// # Errors
///
/// Returns `403` without `sso view` and `404` for an unknown provider.
#[utoipa::path(
    get,
    path = "/api/v1/sso/providers/{id}",
    operation_id = "getSsoProvider",
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = ProviderView), (status = 404, description = "not found"))
)]
pub async fn get_provider(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProviderView>, ApiError> {
    actor.require(Permission::SsoView)?;
    let id = parse_provider(&id)?;
    let provider = state
        .sso
        .get_provider(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| DomainError::not_found("identity provider"))?;

    Ok(Json(provider_view(&provider)))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_providers,
            list_oauth_providers,
            create_provider,
            get_provider,
            update_provider,
            delete_provider,
            toggle_provider,
            sign_in_providers,
            discover,
            authorize,
            callback,
            list_identities,
            link_identity,
            unlink_identity,
            issue_handoff,
            redeem_handoff,
            list_passkeys,
            start_passkey_registration,
            finish_passkey_registration,
            start_passkey_sign_in,
            finish_passkey_sign_in,
            remove_passkey
        ),
        components(schemas(
            ProviderRequest,
            ProviderView,
            OAuthProviderView,
            ProviderToggle,
            AuthorizeRequest,
            RedirectView,
            CallbackRequest,
            DiscoverRequest,
            DiscoveryView,
            LinkRequest,
            LinkedIdentityView,
            HandoffIssue,
            HandoffView,
            HandoffRedeem,
            PasskeyStart,
            PasskeyFinishRegistration,
            PasskeySignInStart,
            PasskeySignInFinish,
            ChallengeView,
            PasskeyView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
