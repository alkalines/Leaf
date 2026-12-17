//! `/users`: self-service, password, 2FA and administrator management.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use http_core::{
    ApiError, AppState, AuthenticatedActor, CurrentUser, Page, PageQuery, require_admin_for,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::ToSchema;

/// What a caller posts to register.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RegisterRequest {
    /// The address to register.
    pub email: String,
    /// The password to store, hashed.
    pub password: String,
    /// Whether the new account administers the installation.
    ///
    /// Only an administrator may set this; a self-registration that sends `true`
    /// is rejected rather than silently downgraded.
    #[serde(default)]
    pub is_admin: Option<bool>,
}

/// One account as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserView {
    /// The account id.
    pub id: String,
    /// The address the account logs in with.
    pub email: String,
    /// Whether the account administers the installation.
    pub is_admin: bool,
    /// Whether 2FA is active.
    pub two_factor_active: bool,
}

/// What a caller changes about their own account.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateSelf {
    /// A new address.
    pub email: Option<String>,
}

/// What an administrator changes about an account.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateUser {
    /// A new address.
    pub email: Option<String>,
    /// Whether the account administers the installation.
    pub is_admin: Option<bool>,
}

/// The current password and its replacement.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasswordChange {
    /// The password as it is now.
    pub current_password: String,
    /// The password to store.
    pub new_password: String,
}

/// A code from the authenticator app.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TotpCode {
    /// The six-digit code.
    pub code: String,
}

/// What starting 2FA activation returns.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TotpActivationView {
    /// The secret, base32.
    pub secret: String,
    /// The `otpauth://` URI to scan.
    pub otpauth_uri: String,
}

/// `GET /users`: every account, for an administrator.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/users",
    operation_id = "listUsers",
    responses((status = 200, body = http_core::PageOf<UserView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<UserView>>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Users).await?;
    let users = state.auth.list_users().await.map_err(ApiError::from)?;
    let mut views = Vec::with_capacity(users.len());
    for user in &users {
        views.push(view(&state, user).await?);
    }

    Ok(Json(query.0.paginate(views)))
}

/// `POST /users`: register an account.
///
/// # Errors
///
/// Returns `409` for a taken address, `422` for a malformed one, and `403` when
/// a non-administrator asks for the administrator role.
#[utoipa::path(
    post,
    path = "/api/v1/users",
    operation_id = "registerUser",
    request_body = RegisterRequest,
    responses((status = 201, body = UserView), (status = 401, description = "no session"), (status = 409, description = "refused"))
)]
pub async fn register(
    State(state): State<AppState>,
    session: Session,
    Json(request): Json<RegisterRequest>,
) -> Result<(StatusCode, Json<UserView>), ApiError> {
    let wants_admin = request.is_admin.unwrap_or(false);
    if wants_admin {
        let actor = current_actor(&state, session)
            .await?
            .ok_or_else(ApiError::forbidden)?;
        require_admin_for(&state, &actor, domain_platform::AclResource::Users).await?;
    }

    let user = state
        .auth
        .register(&request.email, &request.password)
        .await
        .map_err(ApiError::from)?;

    if wants_admin && !user.is_admin() {
        state
            .auth
            .set_admin(user.id(), true)
            .await
            .map_err(ApiError::from)?;
    }

    let stored = state
        .auth
        .find_user(user.id())
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&state, &stored).await?)))
}

/// `GET /users/{id}`: one account.
///
/// # Errors
///
/// Returns `404` for an account the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/users/{id}",
    operation_id = "getUser",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = UserView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<UserView>, ApiError> {
    let id = parse_id(&id)?;
    authorize_target(&state, &actor, id).await?;

    let account = state.auth.find_user(id).await.map_err(ApiError::from)?;

    Ok(Json(view(&state, &account).await?))
}

/// `PATCH /users/{id}`: change an account.
///
/// # Errors
///
/// Returns `404` for an invisible account, `403` when a non-administrator tries
/// to change the role, and `422` for a malformed address.
#[utoipa::path(
    patch,
    path = "/api/v1/users/{id}",
    operation_id = "updateUser",
    request_body = UpdateUser,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = UserView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn update(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateUser>,
) -> Result<Json<UserView>, ApiError> {
    let id = parse_id(&id)?;
    authorize_target(&state, &actor, id).await?;

    if changes.is_admin.is_some() && !actor.is_root_admin() {
        return Err(ApiError::forbidden());
    }

    if let Some(email) = changes.email {
        state
            .auth
            .change_email(id, &email)
            .await
            .map_err(ApiError::from)?;
    }
    if let Some(is_admin) = changes.is_admin {
        state
            .auth
            .set_admin(id, is_admin)
            .await
            .map_err(ApiError::from)?;
    }

    let account = state.auth.find_user(id).await.map_err(ApiError::from)?;

    Ok(Json(view(&state, &account).await?))
}

/// `DELETE /users/{id}`: remove an account.
///
/// # Errors
///
/// Returns `404` for an account the caller may not see.
#[utoipa::path(
    delete,
    path = "/api/v1/users/{id}",
    operation_id = "removeUser",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn remove(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_id(&id)?;
    authorize_target(&state, &actor, id).await?;

    state.auth.delete_user(id).await.map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}
/// `GET /users/me`: the logged-in account.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/users/me",
    operation_id = "getMe",
    responses((status = 200, body = UserView), (status = 401, description = "no session"), (status = 401, description = "refused"))
)]
pub async fn me(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<UserView>, ApiError> {
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&state, &account).await?))
}

/// `PATCH /users/me`: change the logged-in account.
///
/// # Errors
///
/// Returns `422` for a malformed address.
#[utoipa::path(
    patch,
    path = "/api/v1/users/me",
    operation_id = "updateMe",
    request_body = UpdateSelf,
    responses((status = 200, body = UserView), (status = 401, description = "no session"), (status = 422, description = "refused"))
)]
pub async fn update_me(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(changes): Json<UpdateSelf>,
) -> Result<Json<UserView>, ApiError> {
    if let Some(email) = changes.email {
        state
            .auth
            .change_email(user.id, &email)
            .await
            .map_err(ApiError::from)?;
    }

    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&state, &account).await?))
}

/// `PUT /users/me/password`: change the password.
///
/// # Errors
///
/// Returns `422` when the current password is wrong or the new one is blank.
#[utoipa::path(
    put,
    path = "/api/v1/users/me/password",
    operation_id = "changePassword",
    request_body = PasswordChange,
    responses((status = 204, description = "changed"), (status = 401, description = "no session"), (status = 422, description = "refused"))
)]
pub async fn change_password(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .change_password(user.id, &request.current_password, &request.new_password)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/me/two-factor`: start activation.
///
/// # Errors
///
/// Returns `409` when 2FA is already active.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/two-factor",
    operation_id = "beginTwoFactor",
    responses((status = 200, body = TotpActivationView), (status = 401, description = "no session"), (status = 409, description = "refused"))
)]
pub async fn begin_two_factor(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<TotpActivationView>, ApiError> {
    let activation = state
        .auth
        .begin_totp_activation(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(TotpActivationView {
        secret: activation.secret,
        otpauth_uri: activation.uri,
    }))
}

/// `POST /users/me/two-factor/verifications`: confirm activation.
///
/// # Errors
///
/// Returns `422` for a code that does not verify and `409` when nothing is
/// pending.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/two-factor/verifications",
    operation_id = "confirmTwoFactor",
    request_body = TotpCode,
    responses((status = 204, description = "confirmed"), (status = 401, description = "no session"), (status = 422, description = "refused"))
)]
pub async fn confirm_two_factor(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<TotpCode>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .confirm_totp_activation(user.id, &request.code)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /users/me/two-factor`: turn 2FA off.
///
/// # Errors
///
/// Returns `422` for a code that does not verify and `409` when 2FA is not
/// active.
#[utoipa::path(
    delete,
    path = "/api/v1/users/me/two-factor",
    operation_id = "disableTwoFactor",
    request_body = TotpCode,
    responses((status = 204, description = "disabled"), (status = 401, description = "no session"), (status = 422, description = "refused"))
)]
pub async fn disable_two_factor(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<TotpCode>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .deactivate_totp(user.id, &request.code)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// The role-resolved actor behind a session, when there is one.
///
/// Registration is open to anybody, so the handler reads the session itself
/// instead of demanding an authenticated actor extractor.
async fn current_actor(
    state: &AppState,
    session: Session,
) -> Result<Option<domain_access::Actor>, ApiError> {
    let id: Option<UserId> = session
        .get(http_core::SESSION_USER_KEY)
        .await
        .map_err(|_| ApiError::unauthorized())?;

    let Some(id) = id else {
        return Ok(None);
    };

    let user = state.auth.find_user(id).await.map_err(ApiError::from)?;
    let actor = state
        .roles
        .actor_for(user.id(), user.is_admin())
        .await
        .map_err(ApiError::from)?;

    Ok(Some(actor))
}

async fn view(state: &AppState, user: &domain_users::User) -> Result<UserView, ApiError> {
    let actor = state
        .roles
        .actor_for(user.id(), user.is_admin())
        .await
        .map_err(ApiError::from)?;

    Ok(UserView {
        id: user.id().to_string(),
        email: user.email().as_str().to_owned(),
        is_admin: actor.is_admin(),
        two_factor_active: user.totp_secret().is_some(),
    })
}

/// Parse a path id.
///
/// # Errors
///
/// Returns `400` for text that is not an id.
fn parse_id(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed id"))
}

/// A caller may act on their own account; any other account needs an
/// administrator holding the `users` ACL grant.
///
/// # Errors
///
/// Returns `404`, not `403`, for a non-administrator acting on somebody
/// else's account: the panel must not confirm that the account exists.
async fn authorize_target(
    state: &AppState,
    actor: &domain_access::Actor,
    target: UserId,
) -> Result<(), ApiError> {
    if actor.user_id() == target {
        return Ok(());
    }
    if !actor.is_admin() {
        return Err(DomainError::not_found("user").into());
    }
    require_admin_for(state, actor, domain_platform::AclResource::Users).await
}

/// Build the user router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/users", route_get(list).post(register))
        .route("/api/v1/users/me", route_get(me).patch(update_me))
        .route("/api/v1/users/me/password", route_put(change_password))
        .route("/api/v1/users/me/two-factor", route_post(begin_two_factor))
        .route(
            "/api/v1/users/me/two-factor/verifications",
            route_post(confirm_two_factor),
        )
        .route(
            "/api/v1/users/me/two-factor",
            axum::routing::delete(disable_two_factor),
        )
        .route(
            "/api/v1/users/{id}",
            route_get(get).patch(update).delete(remove),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            register,
            get,
            update,
            remove,
            me,
            update_me,
            change_password,
            begin_two_factor,
            confirm_two_factor,
            disable_two_factor
        ),
        components(schemas(
            UserView,
            RegisterRequest,
            UpdateUser,
            UpdateSelf,
            PasswordChange,
            TotpCode,
            TotpActivationView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
