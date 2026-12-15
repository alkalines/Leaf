//! `POST /sessions`, `GET /sessions/current`, `DELETE /sessions/current`.
//!
//! Login is session creation: the session carries the user id, and every later
//! request reads it back through [`http_core::CurrentUser`].

use app_auth::Credentials;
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
    Json(request): Json<LoginRequest>,
) -> Result<Json<SessionView>, ApiError> {
    let authenticated = state
        .auth
        .login(&Credentials {
            email: request.email,
            password: request.password,
            totp_code: request.totp_code,
        })
        .await
        .map_err(|error| match error {
            leaf_kernel::error::DomainError::Forbidden => ApiError::unauthorized(),
            other => ApiError::from(other),
        })?;

    session
        .insert(SESSION_USER_KEY, authenticated.user.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;

    Ok(Json(SessionView {
        user_id: authenticated.user.id().to_string(),
        email: authenticated.user.email().as_str().to_owned(),
        is_admin: authenticated.user.is_admin(),
    }))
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
        is_admin: account.is_admin(),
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
        paths(login, current, logout),
        components(schemas(LoginRequest, SessionView))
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
}
