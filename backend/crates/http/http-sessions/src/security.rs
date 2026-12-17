//! Panel security endpoints: email second factors, LDAP, social login, login
//! throttling, SSO, device sessions, and password reset.

use std::net::SocketAddr;

use app_auth::{DeviceInfo, LoginAttempt, LoginOutcome};
use axum::extract::{ConnectInfo, FromRequestParts, Path, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{delete, get as route_get, post as route_post};
use axum::{Json, Router};
use domain_users::{LdapSettings, LoginThrottle, SocialLoginSettings};
use http_core::{
    ApiError, AppState, AuthenticatedActor, CurrentUser, SESSION_ID_KEY, SESSION_USER_KEY,
    require_admin_for,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::ToSchema;

use crate::SessionView;

/// The client address and user agent, when the connection carries them.
#[derive(Debug, Clone)]
pub struct ClientDevice(pub DeviceInfo);

impl FromRequestParts<AppState> for ClientDevice {
    type Rejection = std::convert::Infallible;

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the axum extractor signature is async"
    )]
    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let address = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| address.ip().to_string());
        let user_agent = parts
            .headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("unknown")
            .to_owned();
        Ok(Self(DeviceInfo {
            device: user_agent,
            address,
        }))
    }
}

/// What a caller posts to log in with an email second factor.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SecureLoginRequest {
    /// The registered address.
    pub email: String,
    /// The password as typed.
    pub password: String,
    /// The authenticator code, when TOTP is active.
    #[serde(default)]
    pub totp_code: Option<String>,
    /// The emailed second-factor code, when one was sent.
    #[serde(default)]
    pub email_code: Option<String>,
}

/// The result of a login that may need an emailed code.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginResultView {
    /// The login succeeded.
    Authenticated {
        /// The session details.
        session: SessionView,
    },
    /// An emailed code was sent; submit it to finish logging in.
    EmailCodeRequired,
}

/// What a caller posts to request a password reset.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ForgotPassword {
    /// The account address.
    pub email: String,
}

/// What a caller posts to complete a password reset.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetPassword {
    /// The account address.
    pub email: String,
    /// The emailed code.
    pub code: String,
    /// The new password.
    pub new_password: String,
}

/// What a caller posts to exchange an SSO token for a session.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SsoLogin {
    /// The signed token.
    pub token: String,
}

/// One device session as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserSessionView {
    /// The session id.
    pub id: String,
    /// The device description.
    pub device: String,
    /// The client address.
    pub address: Option<String>,
    /// `user` or `support`.
    pub kind: String,
    /// When it opened.
    pub created_at: String,
    /// When it expires.
    pub expires_at: String,
    /// Whether it was revoked.
    pub revoked: bool,
}

/// The LDAP configuration as reads render it; the bind password is omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LdapView {
    /// Whether enabled.
    pub enabled: bool,
    /// Server address.
    pub server: String,
    /// Port.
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
    /// Whether enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Server address.
    #[serde(default)]
    pub server: String,
    /// Port.
    pub port: u16,
    /// Bind distinguished name.
    #[serde(default)]
    pub bind_dn: String,
    /// Bind password, when set.
    pub bind_password: Option<String>,
    /// User search base.
    #[serde(default)]
    pub user_search_base: String,
    /// Whether LDAPS is used.
    #[serde(default)]
    pub use_tls: bool,
}

/// The social login configuration as reads render it; the secret is omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SocialView {
    /// Whether enabled.
    pub enabled: bool,
    /// Client id.
    pub client_id: String,
    /// Whether a secret is stored.
    pub has_client_secret: bool,
    /// Callback URL.
    pub callback_url: String,
}

/// What an administrator posts to save social login settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveSocial {
    /// Whether enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Client id.
    #[serde(default)]
    pub client_id: String,
    /// Client secret.
    #[serde(default)]
    pub client_secret: String,
    /// Callback URL.
    #[serde(default)]
    pub callback_url: String,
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

/// What a caller posts to toggle their email second factor.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
pub struct SetEmailTwoFactor {
    /// Whether emailed codes are required.
    pub enabled: bool,
}

/// A signed SSO token.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SsoTokenView {
    /// The token.
    pub token: String,
}

/// `POST /sessions/login`: log in with throttling, LDAP, TOTP, and email second
/// factors.
///
/// # Errors
///
/// Returns `401` for invalid credentials or codes and `429` while banned.
#[utoipa::path(post, path = "/api/v1/sessions/login", operation_id = "secureLogin", request_body = SecureLoginRequest, responses((status = 200, body = LoginResultView), (status = 401, description = "wrong credentials, or a missing or invalid code"), (status = 429, description = "too many attempts")))]
pub async fn secure_login(
    State(state): State<AppState>,
    session: Session,
    ClientDevice(device): ClientDevice,
    Json(request): Json<SecureLoginRequest>,
) -> Result<Json<LoginResultView>, ApiError> {
    let attempt = LoginAttempt {
        email: request.email,
        password: request.password,
        totp_code: request.totp_code,
        email_code: request.email_code,
    };
    let outcome = state
        .security
        .login(&attempt, &device)
        .await
        .map_err(|error| match error {
            DomainError::Forbidden => ApiError::unauthorized(),
            other => ApiError::from(other),
        })?;
    match outcome {
        LoginOutcome::Authenticated { user, session_id } => {
            session
                .insert(SESSION_USER_KEY, user.id())
                .await
                .map_err(|_| ApiError::unauthorized())?;
            session
                .insert(SESSION_ID_KEY, session_id)
                .await
                .map_err(|_| ApiError::unauthorized())?;
            Ok(Json(LoginResultView::Authenticated {
                session: SessionView {
                    user_id: user.id().to_string(),
                    email: user.email().as_str().to_owned(),
                    is_admin: crate::is_admin(&state, &user).await?,
                },
            }))
        }
        LoginOutcome::EmailCodeRequired => Ok(Json(LoginResultView::EmailCodeRequired)),
    }
}

/// `POST /sessions/password-reset/request`.
///
/// # Errors
///
/// Never fails for unknown addresses; propagates mail failures.
#[utoipa::path(post, path = "/api/v1/sessions/password-reset/request", operation_id = "requestPasswordReset", request_body = ForgotPassword, responses((status = 204, description = "code sent"), (status = 422, description = "malformed address")))]
pub async fn request_password_reset(
    State(state): State<AppState>,
    Json(request): Json<ForgotPassword>,
) -> Result<StatusCode, ApiError> {
    state
        .security
        .request_password_reset(&request.email)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/password-reset`.
///
/// # Errors
///
/// Returns `403` for an invalid or reused token and `422` for a blank password.
#[utoipa::path(post, path = "/api/v1/sessions/password-reset", operation_id = "resetPassword", request_body = ResetPassword, responses((status = 204, description = "password reset"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn reset_password(
    State(state): State<AppState>,
    Json(request): Json<ResetPassword>,
) -> Result<StatusCode, ApiError> {
    state
        .security
        .reset_password(&request.email, &request.code, &request.new_password)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/sso`.
///
/// # Errors
///
/// Returns `403` for an expired or forged token.
#[utoipa::path(post, path = "/api/v1/sessions/sso", operation_id = "ssoLogin", request_body = SsoLogin, responses((status = 200, body = SessionView), (status = 403, description = "refused")))]
pub async fn sso_login(
    State(state): State<AppState>,
    session: Session,
    ClientDevice(device): ClientDevice,
    Json(request): Json<SsoLogin>,
) -> Result<Json<SessionView>, ApiError> {
    let (user, session_id) = state
        .security
        .sso_login(&request.token, &device)
        .await
        .map_err(ApiError::from)?;
    session
        .insert(SESSION_USER_KEY, user.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(SESSION_ID_KEY, session_id)
        .await
        .map_err(|_| ApiError::unauthorized())?;
    Ok(Json(SessionView {
        user_id: user.id().to_string(),
        email: user.email().as_str().to_owned(),
        is_admin: crate::is_admin(&state, &user).await?,
    }))
}

/// `GET /users/me/sessions`.
///
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/users/me/sessions", operation_id = "listUserSessions", responses((status = 200, body = Vec<UserSessionView>), (status = 401, description = "no session")))]
pub async fn list_sessions(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<UserSessionView>>, ApiError> {
    let sessions = state
        .security
        .sessions(user.id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(sessions.iter().map(user_session_view).collect()))
}

/// `DELETE /users/me/sessions/{id}`.
///
/// # Errors
///
/// Returns `404` for an unknown or other account's session.
#[utoipa::path(delete, path = "/api/v1/users/me/sessions/{id}", operation_id = "revokeUserSession", params(("id" = String, description = "The session id")), responses((status = 204, description = "revoked"), (status = 401, description = "no session"), (status = 404, description = "not found")))]
pub async fn revoke_session(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let session_id =
        uuid::Uuid::parse_str(&id).map_err(|_| ApiError::bad_request("malformed session id"))?;
    state
        .security
        .revoke_session(user.id, session_id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/me/sso-token`: issue a signed, expiring SSO token.
///
/// # Errors
///
/// Propagates cipher and storage failures.
#[utoipa::path(post, path = "/api/v1/users/me/sso-token", operation_id = "issueSsoToken", responses((status = 200, body = SsoTokenView), (status = 401, description = "no session")))]
pub async fn issue_sso_token(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<SsoTokenView>, ApiError> {
    let token = state
        .security
        .issue_sso_token(user.id, 300)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(SsoTokenView { token }))
}

/// `POST /users/me/email-two-factor`.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(post, path = "/api/v1/users/me/email-two-factor", operation_id = "setEmailTwoFactor", request_body = SetEmailTwoFactor, responses((status = 204, description = "updated"), (status = 401, description = "no session")))]
pub async fn set_email_two_factor(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<SetEmailTwoFactor>,
) -> Result<StatusCode, ApiError> {
    state
        .security
        .set_email_two_factor(user.id, request.enabled)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/{id}/disable-two-factor`: disable an account's 2FA.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown account.
#[utoipa::path(post, path = "/api/v1/users/{id}/disable-two-factor", operation_id = "adminDisableTwoFactor", params(("id" = String, description = "The account id")), responses((status = 204, description = "disabled"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn admin_disable_two_factor(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let user_id: leaf_kernel::id::UserId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed user id"))?;
    state
        .security
        .disable_two_factor(user_id)
        .await
        .map_err(ApiError::from)?;
    state
        .operations
        .log(
            domain_operations::AuditLogKind::Admin,
            None,
            "disable two-factor".to_owned(),
            Some(user_id.to_string()),
            serde_json::json!({}),
            true,
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /security/ldap`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/security/ldap", operation_id = "getLdapSettings", responses((status = 200, body = Option<LdapView>), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_ldap(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
) -> Result<Json<Option<LdapView>>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let settings = state.security.ldap().await.map_err(ApiError::from)?;
    Ok(Json(settings.as_ref().map(ldap_view)))
}

/// `PUT /security/ldap`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an incomplete config.
#[utoipa::path(put, path = "/api/v1/security/ldap", operation_id = "saveLdapSettings", request_body = SaveLdap, responses((status = 200, body = LdapView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_ldap(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<SaveLdap>,
) -> Result<Json<LdapView>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let settings = state
        .security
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

/// `GET /security/social`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/security/social", operation_id = "getSocialLoginSettings", responses((status = 200, body = Option<SocialView>), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_social(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
) -> Result<Json<Option<SocialView>>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let settings = state.security.social().await.map_err(ApiError::from)?;
    Ok(Json(settings.as_ref().map(social_view)))
}

/// `PUT /security/social`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an incomplete config.
#[utoipa::path(put, path = "/api/v1/security/social", operation_id = "saveSocialLoginSettings", request_body = SaveSocial, responses((status = 200, body = SocialView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_social(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<SaveSocial>,
) -> Result<Json<SocialView>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let settings = state
        .security
        .save_social(
            request.enabled,
            request.client_id,
            request.client_secret,
            request.callback_url,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(social_view(&settings)))
}

/// `GET /security/throttle`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/security/throttle", operation_id = "getLoginThrottle", responses((status = 200, body = ThrottleView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_throttle(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
) -> Result<Json<ThrottleView>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let throttle = state.security.throttle().await.map_err(ApiError::from)?;
    Ok(Json(throttle_view(throttle)))
}

/// `PUT /security/throttle`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for zero values.
#[utoipa::path(put, path = "/api/v1/security/throttle", operation_id = "saveLoginThrottle", request_body = SaveThrottle, responses((status = 200, body = ThrottleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_throttle(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<SaveThrottle>,
) -> Result<Json<ThrottleView>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Settings).await?;
    let throttle = state
        .security
        .save_throttle(request.max_attempts, request.ban_seconds)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(throttle_view(throttle)))
}

fn user_session_view(session: &domain_users::UserSession) -> UserSessionView {
    UserSessionView {
        id: session.id().to_string(),
        device: session.device().to_owned(),
        address: session.address().map(ToOwned::to_owned),
        kind: match session.kind() {
            domain_users::SessionKind::User => "user",
            domain_users::SessionKind::Support => "support",
        }
        .to_owned(),
        created_at: session.created_at().to_string(),
        expires_at: session.expires_at().to_string(),
        revoked: session.is_revoked(),
    }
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

fn social_view(settings: &SocialLoginSettings) -> SocialView {
    SocialView {
        enabled: settings.is_enabled(),
        client_id: settings.client_id().to_owned(),
        has_client_secret: settings.has_client_secret(),
        callback_url: settings.callback_url().to_owned(),
    }
}

fn throttle_view(throttle: LoginThrottle) -> ThrottleView {
    ThrottleView {
        max_attempts: throttle.max_attempts(),
        ban_seconds: throttle.ban_seconds(),
    }
}

/// What a support identity posts to open a session.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SupportLogin {
    /// The support token shown when the grant was created.
    pub token: String,
}

/// `POST /sessions/support`: exchange an active support token for a session.
///
/// # Errors
///
/// Returns `403` when the token does not match an active grant.
#[utoipa::path(post, path = "/api/v1/sessions/support", operation_id = "supportLogin", request_body = SupportLogin, responses((status = 200, body = SessionView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn support_login(
    State(state): State<AppState>,
    session: Session,
    ClientDevice(device): ClientDevice,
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
    let support = state
        .security
        .open_support_session(root.id(), &device)
        .await
        .map_err(ApiError::from)?;
    session
        .insert(SESSION_USER_KEY, root.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    session
        .insert(SESSION_ID_KEY, support.id())
        .await
        .map_err(|_| ApiError::unauthorized())?;
    state
        .operations
        .log(
            domain_operations::AuditLogKind::Login,
            Some(root.id()),
            "support access login".to_owned(),
            None,
            serde_json::json!({}),
            true,
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(SessionView {
        user_id: root.id().to_string(),
        email: root.email().as_str().to_owned(),
        is_admin: crate::is_admin(&state, &root).await?,
    }))
}

/// Build the panel security router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sessions/login", route_post(secure_login))
        .route(
            "/api/v1/sessions/password-reset/request",
            route_post(request_password_reset),
        )
        .route(
            "/api/v1/sessions/password-reset",
            route_post(reset_password),
        )
        .route("/api/v1/sessions/sso", route_post(sso_login))
        .route("/api/v1/sessions/support", route_post(support_login))
        .route("/api/v1/users/me/sessions", route_get(list_sessions))
        .route("/api/v1/users/me/sessions/{id}", delete(revoke_session))
        .route("/api/v1/users/me/sso-token", route_post(issue_sso_token))
        .route(
            "/api/v1/users/me/email-two-factor",
            route_post(set_email_two_factor),
        )
        .route(
            "/api/v1/users/{id}/disable-two-factor",
            route_post(admin_disable_two_factor),
        )
        .route("/api/v1/security/ldap", route_get(get_ldap).put(save_ldap))
        .route(
            "/api/v1/security/social",
            route_get(get_social).put(save_social),
        )
        .route(
            "/api/v1/security/throttle",
            route_get(get_throttle).put(save_throttle),
        )
}
