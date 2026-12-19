//! `/sessions`: login with a two-factor challenge, verification, logout,
//! device-session management, LDAP and throttle settings, and support access.

use app_auth::{ChallengeMethod, ChallengeVerification, LoginInput, LoginOutcome, SessionStart};
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete as route_delete, get, post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_sessions::DeviceSession;
use domain_users::{LdapSettings, LoginThrottle};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SESSION_DEVICE_KEY, SESSION_USER_KEY,
    SearchPageQuery, SortDirection, resolve_sort, sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::SessionId;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::{IntoParams, ToSchema};

/// The tower-session key recording the support grant token behind a support
/// session, so requests end as soon as the grant is revoked.
pub const SUPPORT_ACCESS_TOKEN_KEY: &str = "support_access_token";

/// Rejects requests made by a support session whose grant is no longer active.
///
/// The support grant token is recorded in the tower session when the support
/// login opens the session; revoking or expiring the grant clears the session
/// on its next request.
pub struct SupportGrantActive;

impl FromRequestParts<AppState> for SupportGrantActive {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::unauthorized())?;
        if let Some(token) = session
            .get::<String>(SUPPORT_ACCESS_TOKEN_KEY)
            .await
            .ok()
            .flatten()
        {
            let active = state
                .panel
                .verify_support_token(&token)
                .await
                .map_err(ApiError::from)?;
            if !active {
                session.clear().await;
                return Err(ApiError::unauthorized());
            }
        }

        Ok(Self)
    }
}

/// What a caller posts to log in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LoginRequest {
    /// The registered email or username.
    pub identifier: String,
    /// The password as typed.
    pub password: String,
    /// The captcha response, when the installation enables captcha.
    #[serde(default)]
    pub captcha_response: Option<String>,
    /// Whether the session should be remembered across restarts.
    #[serde(default)]
    pub remember_me: bool,
}

/// What a caller posts to complete a two-factor challenge.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VerificationRequest {
    /// The challenge token from the login response.
    pub token: String,
    /// The authenticator, emailed, or recovery code.
    pub code: String,
}

/// Who is logged in.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionView {
    /// The account id.
    pub user_id: String,
    /// The address the account logs in with.
    pub email: String,
    /// The account's username, when set.
    pub username: Option<String>,
    /// The account's display name, when set.
    pub display_name: Option<String>,
    /// The account's avatar reference, when set.
    pub avatar: Option<String>,
    /// Whether the account administers the installation.
    pub is_admin: bool,
    /// The caller's effective permissions, as permission names.
    pub permissions: Vec<String>,
    /// Whether two-factor is active.
    pub two_factor_active: bool,
}

/// The response of a login that needs a second factor.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ChallengeView {
    /// The opaque challenge token to present at verification.
    pub token: String,
    /// The methods the account can use.
    pub methods: Vec<String>,
}

/// Either an authenticated session or a two-factor challenge.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(untagged)]
pub enum LoginResponse {
    /// The session is authenticated.
    Session(SessionView),
    /// A second factor is required before the session authenticates.
    Challenge(ChallengeView),
}

/// One tracked device session as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeviceSessionView {
    /// The session identifier.
    pub id: String,
    /// The operator-facing device name.
    pub name: String,
    /// The client address, when known.
    pub ip: Option<String>,
    /// The client user agent, when known.
    pub user_agent: Option<String>,
    /// When the session was created, RFC 3339.
    pub created_at: String,
    /// When the session last authenticated a request, RFC 3339.
    pub last_active_at: String,
    /// The absolute expiry, RFC 3339.
    pub expires_at: String,
    /// Whether the session was a remember-me login.
    pub remember_me: bool,
    /// Whether this is the session making the request.
    pub current: bool,
}

/// What a caller changes about a session.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RenameSession {
    /// The new device name.
    pub name: String,
}

/// `POST /sessions`: log in and start a session, or start a challenge.
///
/// # Errors
///
/// Returns `401` for wrong credentials, `422` for an invalid captcha, `403`
/// for an externally managed account, and `429` when the login burst is
/// exhausted.
#[utoipa::path(
    post,
    path = "/api/v1/sessions",
    operation_id = "login",
    request_body = LoginRequest,
    responses(
        (status = 200, body = SessionView),
        (status = 202, body = ChallengeView),
        (status = 401, description = "wrong credentials"),
        (status = 422, description = "invalid captcha"),
        (status = 429, description = "rate limited")
    )
)]
pub async fn login(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Result<(StatusCode, Json<LoginResponse>), ApiError> {
    let outcome = state
        .auth
        .login(&LoginInput {
            identifier: request.identifier,
            password: request.password,
            captcha_response: request.captcha_response,
            client_ip: client_ip(&headers),
        })
        .await
        .map_err(map_login_error)?;

    match outcome {
        LoginOutcome::Challenge(challenge) => Ok((
            StatusCode::ACCEPTED,
            Json(LoginResponse::Challenge(ChallengeView {
                token: challenge.token,
                methods: challenge
                    .methods
                    .into_iter()
                    .map(|method| match method {
                        ChallengeMethod::Totp => "totp".to_owned(),
                        ChallengeMethod::Email => "email".to_owned(),
                        ChallengeMethod::Recovery => "recovery".to_owned(),
                    })
                    .collect(),
            })),
        )),
        LoginOutcome::Authenticated(user) => {
            let view =
                start_session(&state, &session, &headers, &user, request.remember_me).await?;
            Ok((StatusCode::OK, Json(LoginResponse::Session(view))))
        }
    }
}

/// `POST /sessions/verifications`: complete a two-factor challenge.
///
/// # Errors
///
/// Returns `401` for an unknown or expired challenge or wrong code.
#[utoipa::path(
    post,
    path = "/api/v1/sessions/verifications",
    operation_id = "verifyLogin",
    request_body = VerificationRequest,
    responses(
        (status = 200, body = SessionView),
        (status = 401, description = "challenge or code refused")
    )
)]
pub async fn verify_login(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<VerificationRequest>,
) -> Result<Json<SessionView>, ApiError> {
    let user = state
        .auth
        .verify_challenge(&ChallengeVerification {
            token: request.token,
            code: request.code,
        })
        .await
        .map_err(|_| ApiError::invalid_code())?;

    let view = start_session(&state, &session, &headers, &user, false).await?;

    Ok(Json(view))
}

/// `GET /sessions/current`: who the session belongs to.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/sessions/current",
    operation_id = "getCurrentSession",
    responses(
        (status = 200, body = SessionView),
        (status = 401, description = "no session")
    )
)]
pub async fn current(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<Json<SessionView>, ApiError> {
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(SessionView {
        user_id: account.id().to_string(),
        email: account.email().as_str().to_owned(),
        username: account.username().map(ToString::to_string),
        display_name: account.profile().display_name().map(ToOwned::to_owned),
        avatar: account.profile().avatar().map(ToOwned::to_owned),
        is_admin: user.is_admin,
        permissions: permission_names(&user.permissions),
        two_factor_active: account.totp_secret().is_some() || account.email_mfa_enabled(),
    }))
}

/// `DELETE /sessions/current`: log out.
#[utoipa::path(
    delete,
    path = "/api/v1/sessions/current",
    operation_id = "logout",
    responses((status = 204, description = "logged out"))
)]
pub async fn logout(State(state): State<AppState>, session: Session) -> StatusCode {
    let user_id = session
        .get::<leaf_kernel::id::UserId>(http_core::SESSION_USER_KEY)
        .await
        .ok()
        .flatten();
    if let Some(user_id) = user_id
        && let Ok(Some(device)) = session.get::<SessionId>(SESSION_DEVICE_KEY).await
    {
        let _ = state.session_service.revoke_any(user_id, device).await;
    }
    session.clear().await;

    StatusCode::NO_CONTENT
}

/// `GET /sessions`: the caller's device sessions.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/sessions",
    operation_id = "listSessions",
    responses((status = 200, body = http_core::PageOf<DeviceSessionView>), (status = 401, description = "no session"))
)]
pub async fn list(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    session: Session,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<DeviceSessionView>>, ApiError> {
    let current = session
        .get::<SessionId>(SESSION_DEVICE_KEY)
        .await
        .ok()
        .flatten();
    let sessions = state
        .session_service
        .list(user.id)
        .await
        .map_err(ApiError::from)?;

    let views: Vec<DeviceSessionView> = sessions
        .iter()
        .map(|device| device_view(device, current))
        .collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.id)
    })))
}

/// `PATCH /sessions/{id}`: rename one of the caller's sessions.
///
/// # Errors
///
/// Returns `404` for an unknown session and `422` for a blank name.
#[utoipa::path(
    patch,
    path = "/api/v1/sessions/{id}",
    operation_id = "renameSession",
    request_body = RenameSession,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = DeviceSessionView), (status = 404, description = "refused"))
)]
pub async fn rename(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RenameSession>,
) -> Result<Json<DeviceSessionView>, ApiError> {
    let id: SessionId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed session id"))?;
    let device = state
        .session_service
        .rename(user.id, id, request.name)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(device_view(&device, None)))
}

/// `DELETE /sessions/{id}`: revoke one of the caller's sessions.
///
/// # Errors
///
/// Returns `404` for an unknown session.
#[utoipa::path(
    delete,
    path = "/api/v1/sessions/{id}",
    operation_id = "revokeSession",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "revoked"), (status = 404, description = "refused"))
)]
pub async fn revoke(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: SessionId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed session id"))?;
    state
        .session_service
        .revoke(user.id, id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /sessions/others`: revoke every other session of the caller.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    delete,
    path = "/api/v1/sessions/others",
    operation_id = "revokeOtherSessions",
    responses((status = 204, description = "revoked"))
)]
pub async fn revoke_others(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    session: Session,
) -> Result<StatusCode, ApiError> {
    let current = session
        .get::<SessionId>(SESSION_DEVICE_KEY)
        .await
        .ok()
        .flatten();
    state
        .session_service
        .revoke_others(user.id, current)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// The filters, sort, and page of effective permission lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PermissionListQuery {
    /// Only permissions whose name contains this text, ignoring case.
    pub permission: Option<String>,
    /// Sort key: `permission`; defaults to `permission`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the permission name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /sessions/permissions`: the caller's effective permissions.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/sessions/permissions",
    operation_id = "getEffectivePermissions",
    params(PermissionListQuery),
    responses((status = 200, body = http_core::PageOf<String>))
)]
pub async fn permissions(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Query(query): Query<PermissionListQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    let set = state
        .access
        .permissions_of(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let filter = text_filter(query.permission.as_deref());
    let _ = resolve_sort(query.sort.as_deref(), "permission", &["permission"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut names: Vec<String> = set
        .names()
        .into_iter()
        .filter(|name| text_matches(name, filter.as_deref()))
        .collect();
    sort_strings(&mut names, direction, Clone::clone);
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(names, Clone::clone)))
}

/// The LDAP configuration as reads render it; the bind password is omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LdapView {
    /// Whether LDAP authentication is enabled.
    pub enabled: bool,
    /// Server address.
    pub server: String,
    /// Server port.
    pub port: u16,
    /// Bind distinguished name.
    pub bind_dn: String,
    /// Whether a bind password is stored.
    pub has_bind_password: bool,
    /// User search base.
    pub user_search_base: String,
    /// Whether LDAPS is used.
    pub use_tls: bool,
}

/// What an administrator posts to save LDAP settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveLdap {
    /// Whether LDAP authentication is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Server address.
    #[serde(default)]
    pub server: String,
    /// Server port.
    pub port: u16,
    /// Bind distinguished name.
    #[serde(default)]
    pub bind_dn: String,
    /// Bind password, when setting or replacing it.
    pub bind_password: Option<String>,
    /// User search base.
    #[serde(default)]
    pub user_search_base: String,
    /// Whether LDAPS is used.
    #[serde(default)]
    pub use_tls: bool,
}

/// The login throttling policy.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct ThrottleView {
    /// Failed-attempt limit.
    pub max_attempts: u32,
    /// Ban duration in seconds.
    pub ban_seconds: u64,
}

/// What an administrator posts to save throttling settings.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
pub struct SaveThrottle {
    /// Failed-attempt limit.
    pub max_attempts: u32,
    /// Ban duration in seconds.
    pub ban_seconds: u64,
}

/// What a support identity posts to open a session.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SupportLogin {
    /// The support token shown when the grant was created.
    pub token: String,
}

/// `GET /security/ldap`: the stored LDAP configuration.
///
/// # Errors
///
/// Returns `403` without `sso view`.
#[utoipa::path(
    get,
    path = "/api/v1/security/ldap",
    operation_id = "getLdapSettings",
    responses((status = 200, body = Option<LdapView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn get_ldap(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<Json<Option<LdapView>>, ApiError> {
    actor.require(Permission::SsoView)?;
    let settings = state.auth.ldap().await.map_err(ApiError::from)?;
    Ok(Json(settings.as_ref().map(ldap_view)))
}

/// `PUT /security/ldap`: save the LDAP configuration.
///
/// # Errors
///
/// Returns `403` without `sso update` and `422` for an incomplete config.
#[utoipa::path(
    put,
    path = "/api/v1/security/ldap",
    operation_id = "saveLdapSettings",
    request_body = SaveLdap,
    responses((status = 200, body = LdapView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn save_ldap(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<SaveLdap>,
) -> Result<Json<LdapView>, ApiError> {
    actor.require(Permission::SsoUpdate)?;
    let settings = state
        .auth
        .save_ldap(
            request.enabled,
            request.server,
            request.port,
            request.bind_dn,
            request.bind_password,
            request.user_search_base,
            request.use_tls,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ldap_view(&settings)))
}

/// `GET /security/throttle`: the login throttling policy.
///
/// # Errors
///
/// Returns `403` without `settings view`.
#[utoipa::path(
    get,
    path = "/api/v1/security/throttle",
    operation_id = "getLoginThrottle",
    responses((status = 200, body = ThrottleView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn get_throttle(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<Json<ThrottleView>, ApiError> {
    actor.require(Permission::SettingsView)?;
    let throttle = state.auth.throttle().await.map_err(ApiError::from)?;
    Ok(Json(throttle_view(throttle)))
}

/// `PUT /security/throttle`: save the login throttling policy.
///
/// # Errors
///
/// Returns `403` without `settings update` and `422` for zero values.
#[utoipa::path(
    put,
    path = "/api/v1/security/throttle",
    operation_id = "saveLoginThrottle",
    request_body = SaveThrottle,
    responses((status = 200, body = ThrottleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn save_throttle(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<SaveThrottle>,
) -> Result<Json<ThrottleView>, ApiError> {
    actor.require(Permission::SettingsUpdate)?;
    let throttle = state
        .auth
        .save_throttle(request.max_attempts, request.ban_seconds)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(throttle_view(throttle)))
}

/// `POST /sessions/support`: exchange an active support token for a session.
///
/// # Errors
///
/// Returns `403` when the token does not match an active grant.
#[utoipa::path(
    post,
    path = "/api/v1/sessions/support",
    operation_id = "supportLogin",
    request_body = SupportLogin,
    responses((status = 200, body = SessionView), (status = 403, description = "refused"))
)]
pub async fn support_login(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(request): Json<SupportLogin>,
) -> Result<Json<SessionView>, ApiError> {
    let valid = state
        .panel
        .verify_support_token(&request.token)
        .await
        .map_err(ApiError::from)?;
    if !valid {
        return Err(ApiError::forbidden());
    }
    let root = state
        .auth
        .list_users()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .find(domain_users::User::is_admin)
        .ok_or_else(ApiError::forbidden)?;
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let device = state
        .session_service
        .start_support(root.id(), client_ip(&headers), user_agent)
        .await
        .map_err(ApiError::from)?;
    session
        .insert(SESSION_USER_KEY, root.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(SESSION_DEVICE_KEY, device.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(SUPPORT_ACCESS_TOKEN_KEY, request.token)
        .await
        .map_err(|_| ApiError::unauthorized())?;

    Ok(Json(session_view(&state, &root).await?))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            login,
            verify_login,
            current,
            logout,
            list,
            rename,
            revoke,
            revoke_others,
            permissions,
            get_ldap,
            save_ldap,
            get_throttle,
            save_throttle,
            support_login
        ),
        components(schemas(
            LoginRequest,
            VerificationRequest,
            SessionView,
            ChallengeView,
            LoginResponse,
            DeviceSessionView,
            RenameSession,
            LdapView,
            SaveLdap,
            ThrottleView,
            SaveThrottle,
            SupportLogin
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}

/// The login route alone, so the API can rate-limit it without limiting the
/// rest of the session endpoints.
pub fn login_router() -> Router<AppState> {
    Router::new().route("/api/v1/sessions", post(login))
}

/// Build the session router without the login route, so the API can
/// rate-limit login on its own.
pub fn router_without_login() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sessions", get(list))
        .route("/api/v1/sessions/current", get(current).delete(logout))
        .route("/api/v1/sessions/verifications", post(verify_login))
        .route("/api/v1/sessions/support", post(support_login))
        .route("/api/v1/sessions/others", route_delete(revoke_others))
        .route("/api/v1/sessions/permissions", get(permissions))
        .route("/api/v1/security/ldap", get(get_ldap).put(save_ldap))
        .route(
            "/api/v1/security/throttle",
            get(get_throttle).put(save_throttle),
        )
        .route(
            "/api/v1/sessions/{id}",
            axum::routing::patch(rename).delete(revoke),
        )
}

/// Build the session router.
pub fn router() -> Router<AppState> {
    router_without_login().merge(login_router())
}

fn map_login_error(error: DomainError) -> ApiError {
    match error {
        DomainError::Forbidden => ApiError::wrong_credentials(),
        other => ApiError::from(other),
    }
}

async fn start_session(
    state: &AppState,
    session: &Session,
    headers: &HeaderMap,
    user: &domain_users::User,
    remember_me: bool,
) -> Result<SessionView, ApiError> {
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let ip = client_ip(headers);

    let device = state
        .session_service
        .start(SessionStart {
            user_id: user.id(),
            name: device_name(user_agent.as_deref()),
            ip,
            user_agent,
            remember_me,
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

    session_view(state, user).await
}

async fn session_view(
    state: &AppState,
    user: &domain_users::User,
) -> Result<SessionView, ApiError> {
    let permissions = state
        .access
        .permissions_of(user.id())
        .await
        .map_err(ApiError::from)?;

    Ok(SessionView {
        user_id: user.id().to_string(),
        email: user.email().as_str().to_owned(),
        username: user.username().map(ToString::to_string),
        display_name: user.profile().display_name().map(ToOwned::to_owned),
        avatar: user.profile().avatar().map(ToOwned::to_owned),
        is_admin: permissions.is_admin(),
        permissions: permission_names(&permissions),
        two_factor_active: user.totp_secret().is_some() || user.email_mfa_enabled(),
    })
}

fn ldap_view(settings: &LdapSettings) -> LdapView {
    LdapView {
        enabled: settings.is_enabled(),
        server: settings.server().to_owned(),
        port: settings.port(),
        bind_dn: settings.bind_dn().to_owned(),
        has_bind_password: settings.bind_password_ciphertext().is_some(),
        user_search_base: settings.user_search_base().to_owned(),
        use_tls: settings.uses_tls(),
    }
}

fn throttle_view(throttle: LoginThrottle) -> ThrottleView {
    ThrottleView {
        max_attempts: throttle.max_attempts(),
        ban_seconds: throttle.ban_seconds(),
    }
}

fn permission_names(set: &domain_access::PermissionSet) -> Vec<String> {
    set.names()
}

/// The client address as the proxy chain reports it.
fn client_ip(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// A readable device name derived from the user agent.
fn device_name(user_agent: Option<&str>) -> String {
    let Some(agent) = user_agent else {
        return "Unknown device".to_owned();
    };

    if agent.contains("Firefox") {
        "Firefox".to_owned()
    } else if agent.contains("Chrome") {
        "Chrome".to_owned()
    } else if agent.contains("Safari") {
        "Safari".to_owned()
    } else {
        agent.chars().take(48).collect()
    }
}

fn device_view(device: &DeviceSession, current: Option<SessionId>) -> DeviceSessionView {
    DeviceSessionView {
        id: device.id().to_string(),
        name: device.name().to_owned(),
        ip: device.ip().map(ToOwned::to_owned),
        user_agent: device.user_agent().map(ToOwned::to_owned),
        created_at: device.created_at().to_string(),
        last_active_at: device.last_active_at().to_string(),
        expires_at: device.expires_at().to_string(),
        remember_me: device.remember_me(),
        current: current == Some(device.id()),
    }
}
