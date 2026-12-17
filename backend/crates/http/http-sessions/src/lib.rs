//! `POST /sessions`, `GET /sessions/current`, `DELETE /sessions/current`, and
//! the panel security endpoints.
//!
//! Login is session creation: the session carries the user id, and every later
//! request reads it back through [`http_core::CurrentUser`].

pub mod security;

use app_auth::LoginOutcome;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use http_core::{ApiError, AppState, CurrentUser, SESSION_USER_KEY};
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::ToSchema;

/// What a caller posts to log in.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LoginRequest {
    /// The registered address.
    pub email: String,
    /// The password as typed.
    pub password: String,
    /// The authenticator code, when the account has 2FA active.
    #[serde(default)]
    pub totp_code: Option<String>,
}

/// Who is logged in.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionView {
    /// The account id.
    pub user_id: String,
    /// The address the account logs in with.
    pub email: String,
    /// Whether the account administers the installation.
    pub is_admin: bool,
}

/// `POST /sessions`: log in and start a session.
#[utoipa::path(
    post,
    path = "/api/v1/sessions",
    operation_id = "login",
    request_body = LoginRequest,
    responses(
        (status = 200, body = SessionView),
        (status = 401, description = "wrong credentials, or a missing or invalid code"),
        (status = 422, description = "malformed address"),
    )
)]
///
/// # Errors
///
/// Returns `401` for wrong credentials, an unknown address, or a missing or
/// invalid code; `422` for a malformed address.
pub async fn login(
    State(state): State<AppState>,
    session: Session,
    security::ClientDevice(device): security::ClientDevice,
    Json(request): Json<LoginRequest>,
) -> Result<Json<SessionView>, ApiError> {
    let attempt = app_auth::LoginAttempt {
        email: request.email,
        password: request.password,
        totp_code: request.totp_code,
        email_code: None,
    };
    let outcome = state
        .security
        .login(&attempt, &device)
        .await
        .map_err(|error| match error {
            leaf_kernel::error::DomainError::Forbidden => ApiError::unauthorized(),
            other => ApiError::from(other),
        })?;

    let LoginOutcome::Authenticated { user, session_id } = outcome else {
        return Err(ApiError::unauthorized());
    };

    session
        .insert(SESSION_USER_KEY, user.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(http_core::SESSION_ID_KEY, session_id)
        .await
        .map_err(|_| ApiError::unauthorized())?;

    Ok(Json(SessionView {
        user_id: user.id().to_string(),
        email: user.email().as_str().to_owned(),
        is_admin: is_admin(&state, &user).await?,
    }))
}

/// Whether the account is an administrator, considering both the legacy flag
/// and administrative role assignments.
pub(crate) async fn is_admin(
    state: &AppState,
    user: &domain_users::User,
) -> Result<bool, ApiError> {
    let actor = state
        .roles
        .actor_for(user.id(), user.is_admin())
        .await
        .map_err(ApiError::from)?;

    Ok(actor.is_admin())
}

/// `GET /sessions/current`: who the session belongs to.
#[utoipa::path(
    get,
    path = "/api/v1/sessions/current",
    operation_id = "getCurrentSession",
    responses(
        (status = 200, body = SessionView),
        (status = 401, description = "no session"),
    )
)]
///
/// # Errors
///
/// Returns `401` without a session.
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
        is_admin: is_admin(&state, &account).await?,
    }))
}

/// `DELETE /sessions/current`: log out.
#[utoipa::path(
    delete,
    path = "/api/v1/sessions/current",
    operation_id = "logout",
    responses((status = 204, description = "logged out"))
)]
pub async fn logout(session: Session) -> StatusCode {
    session.clear().await;

    StatusCode::NO_CONTENT
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            login,
            current,
            logout,
            security::secure_login,
            security::request_password_reset,
            security::reset_password,
            security::sso_login,
            security::support_login,
            security::list_sessions,
            security::revoke_session,
            security::issue_sso_token,
            security::set_email_two_factor,
            security::admin_disable_two_factor,
            security::get_ldap,
            security::save_ldap,
            security::get_social,
            security::save_social,
            security::get_throttle,
            security::save_throttle,
        ),
        components(schemas(
            LoginRequest,
            SessionView,
            security::SecureLoginRequest,
            security::LoginResultView,
            security::ForgotPassword,
            security::ResetPassword,
            security::SsoLogin,
            security::SupportLogin,
            security::UserSessionView,
            security::LdapView,
            security::SaveLdap,
            security::SocialView,
            security::SaveSocial,
            security::ThrottleView,
            security::SaveThrottle,
            security::SetEmailTwoFactor,
            security::SsoTokenView,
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
        .route("/api/v1/sessions", post(login))
        .route("/api/v1/sessions/current", get(current).delete(logout))
        .merge(security::router())
}
