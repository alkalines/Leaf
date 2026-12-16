//! `/sessions`: login with a two-factor challenge, verification, logout, and
//! device-session management.

use app_auth::{ChallengeMethod, ChallengeVerification, LoginInput, LoginOutcome, SessionStart};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete as route_delete, get, post};
use axum::{Json, Router};
use domain_sessions::DeviceSession;
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, PageQuery, SESSION_DEVICE_KEY, SESSION_USER_KEY,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::SessionId;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::ToSchema;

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
/// Returns `401` for wrong credentials, `422` for an invalid captcha, and `403`
/// for an externally managed account.
#[utoipa::path(
    post,
    path = "/api/v1/sessions",
    operation_id = "login",
    request_body = LoginRequest,
    responses(
        (status = 200, body = SessionView),
        (status = 202, body = ChallengeView),
        (status = 401, description = "wrong credentials"),
        (status = 422, description = "invalid captcha")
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
    if let Ok(Some(device)) = session.get::<SessionId>(SESSION_DEVICE_KEY).await {
        let _ = state.session_service.revoke_any(device).await;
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
    State(state): State<AppState>,
    session: Session,
    query: axum::extract::Query<PageQuery>,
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

    Ok(Json(query.0.paginate(views)))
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

/// `GET /sessions/permissions`: the caller's effective permissions.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/sessions/permissions",
    operation_id = "getEffectivePermissions",
    responses((status = 200, body = Vec<String>))
)]
pub async fn permissions(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Vec<String>>, ApiError> {
    let set = state
        .access
        .permissions_of(actor.user_id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(
        set.to_vec()
            .into_iter()
            .map(|permission| permission.as_str().to_owned())
            .collect(),
    ))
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
            permissions
        ),
        components(schemas(
            LoginRequest,
            VerificationRequest,
            SessionView,
            ChallengeView,
            LoginResponse,
            DeviceSessionView,
            RenameSession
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

/// Build the session router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sessions", post(login).get(list))
        .route("/api/v1/sessions/current", get(current).delete(logout))
        .route("/api/v1/sessions/verifications", post(verify_login))
        .route("/api/v1/sessions/others", route_delete(revoke_others))
        .route("/api/v1/sessions/permissions", get(permissions))
        .route(
            "/api/v1/sessions/{id}",
            axum::routing::patch(rename).delete(revoke),
        )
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

fn permission_names(set: &domain_access::PermissionSet) -> Vec<String> {
    set.to_vec()
        .into_iter()
        .map(|permission| permission.as_str().to_owned())
        .collect()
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
