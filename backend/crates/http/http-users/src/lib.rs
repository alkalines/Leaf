//! `/users`: self-service, profile, password, 2FA, recovery codes, password
//! reset, email verification, and administrator management.

use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_access::Permission;
use domain_users::{AppearanceMode, ProfilePreferences, User, Username};
use http_core::{Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery};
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
    /// The username, when the caller chose one.
    #[serde(default)]
    pub username: Option<String>,
    /// The password to store, hashed.
    pub password: String,
    /// The display name, when supplied.
    #[serde(default)]
    pub display_name: Option<String>,
    /// The captcha response, when the installation enables captcha.
    #[serde(default)]
    pub captcha_response: Option<String>,
    /// Whether the new account administers the installation.
    #[serde(default)]
    pub is_admin: Option<bool>,
}

/// One account as the API renders it.
// The view mirrors the account record, whose flags are independent.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserView {
    /// The account id.
    pub id: String,
    /// The address the account logs in with.
    pub email: String,
    /// The username, when set.
    pub username: Option<String>,
    /// Whether the account administers the installation.
    pub is_admin: bool,
    /// Whether 2FA is active.
    pub two_factor_active: bool,
    /// Whether the email address is verified.
    pub email_verified: bool,
    /// The display name, when set.
    pub display_name: Option<String>,
    /// The preferred language, when set.
    pub language: Option<String>,
    /// The IANA timezone, when set.
    pub timezone: Option<String>,
    /// The appearance mode, when set.
    pub appearance: Option<String>,
    /// The avatar reference, when set.
    pub avatar: Option<String>,
    /// The display customization values, when set.
    pub customization: Option<serde_json::Value>,
    /// The external identifier, when set.
    pub external_id: Option<String>,
    /// Whether an external system manages the account.
    pub externally_managed: bool,
    /// The role names assigned to the account.
    pub roles: Vec<String>,
    /// The caller's effective permissions, on self reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
}

/// What a caller changes about their own account.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateSelf {
    /// A new display name.
    pub display_name: Option<String>,
    /// A new language tag.
    pub language: Option<String>,
    /// A new IANA timezone.
    pub timezone: Option<String>,
    /// A new appearance mode: `system`, `light`, or `dark`.
    pub appearance: Option<String>,
    /// A new avatar reference (data URI), or an explicit null to clear it.
    #[allow(clippy::option_option)]
    #[serde(default, deserialize_with = "double_option")]
    pub avatar: Option<Option<String>>,
    /// Replacement display customization values.
    pub customization: Option<serde_json::Value>,
}

/// What a caller changes about an account as an administrator.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateUser {
    /// A new address.
    pub email: Option<String>,
    /// A new username.
    pub username: Option<String>,
    /// Whether the account administers the installation.
    pub is_admin: Option<bool>,
    /// The external identifier.
    pub external_id: Option<String>,
    /// Whether an external system manages the account.
    pub externally_managed: Option<bool>,
    /// Role ids to assign.
    pub role_ids: Option<Vec<String>>,
}

/// The current password and its replacement.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PasswordChange {
    /// The password as it is now.
    pub current_password: String,
    /// The password to store.
    pub new_password: String,
}

/// An email change requiring the current password.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EmailChange {
    /// The password as it is now.
    pub current_password: String,
    /// The new address.
    pub new_email: String,
}

/// A username change requiring the current password.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UsernameChange {
    /// The password as it is now.
    pub current_password: String,
    /// The new username.
    pub username: String,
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

/// The recovery codes returned once after issuance.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RecoveryCodesView {
    /// The plaintext recovery codes, shown once.
    pub recovery_codes: Vec<String>,
}

/// What a caller posts to request a password reset.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ForgotPasswordRequest {
    /// The address to send the reset link to.
    pub email: String,
}

/// What a caller posts to complete a password reset.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetPasswordRequest {
    /// The reset token.
    pub token: String,
    /// The new password.
    pub new_password: String,
}

/// What a caller posts to verify an email.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    /// The verification token.
    pub token: String,
}

/// The response of a username availability check.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UsernameAvailability {
    /// Whether the username is free.
    pub available: bool,
}

/// `GET /users`: every account, for an administrator.
///
/// # Errors
///
/// Returns `403` without `user list`.
#[utoipa::path(
    get,
    path = "/api/v1/users",
    operation_id = "listUsers",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<UserView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<UserView>>, ApiError> {
    actor.require(Permission::UserList)?;

    let users = state.auth.list_users().await.map_err(ApiError::from)?;

    let mut views = Vec::with_capacity(users.len());
    for user in users {
        views.push(view_with_roles(&state, &user).await?);
    }

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!(
            "{} {} {}",
            view.email,
            view.username.as_deref().unwrap_or_default(),
            view.display_name.as_deref().unwrap_or_default()
        )
    })))
}

/// `POST /users`: register an account.
///
/// # Errors
///
/// Returns `409` for a taken address or username, `422` for malformed input,
/// and `403` when a non-administrator asks for the administrator role.
#[utoipa::path(
    post,
    path = "/api/v1/users",
    operation_id = "registerUser",
    request_body = RegisterRequest,
    responses((status = 201, body = UserView), (status = 409, description = "conflict"), (status = 422, description = "invalid"))
)]
pub async fn register(
    State(state): State<AppState>,
    _support: SupportGrantActive,
    session: Session,
    Json(request): Json<RegisterRequest>,
) -> Result<(StatusCode, Json<UserView>), ApiError> {
    let actor = current_actor(&state, session).await?;
    let wants_admin = request.is_admin.unwrap_or(false);
    if wants_admin && !actor.as_ref().is_some_and(Actor::is_admin) {
        return Err(ApiError::forbidden());
    }

    let user = state
        .auth
        .register_account(app_auth::RegisterInput {
            email: request.email,
            username: request.username,
            password: request.password,
            display_name: request.display_name,
            captcha_response: request.captcha_response,
        })
        .await
        .map_err(ApiError::from)?;

    if wants_admin && !user.is_admin() {
        let context = actor
            .as_ref()
            .map_or_else(|| domain_audit::AuditContext::user(user.id()), Actor::audit);
        state
            .auth
            .set_admin(context, user.id(), true)
            .await
            .map_err(ApiError::from)?;
    }

    // The first account of an installation holds Root Admin, seeded on this
    // first registration.
    let stored = state
        .auth
        .find_user(user.id())
        .await
        .map_err(ApiError::from)?;
    if stored.is_admin() {
        let root = state
            .access
            .ensure_root_admin(leaf_kernel::id::RoleId::new())
            .await
            .map_err(ApiError::from)?;
        state
            .access
            .assign_root_admin(stored.id(), stored.id(), root.id())
            .await
            .map_err(ApiError::from)?;
    }

    Ok((StatusCode::CREATED, Json(view(&stored))))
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
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = UserView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<UserView>, ApiError> {
    let target = resolve_target(&actor, &id)?;
    let account = state.auth.find_user(target).await.map_err(ApiError::from)?;

    Ok(Json(view_with_roles(&state, &account).await?))
}

/// `GET /users/external/{external_id}`: look up an account by its external
/// identifier.
///
/// # Errors
///
/// Returns `403` without `user view` and `404` when no account carries the id.
#[utoipa::path(
    get,
    path = "/api/v1/users/external/{external_id}",
    operation_id = "getUserByExternalId",
    params(("external_id" = String, description = "The external identifier")),
    responses((status = 200, body = UserView), (status = 404, description = "not found"))
)]
pub async fn get_by_external_id(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(external_id): Path<String>,
) -> Result<Json<UserView>, ApiError> {
    actor.require(Permission::UserView)?;

    let account = state
        .auth
        .find_by_external_id(&external_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| DomainError::not_found("user"))?;

    Ok(Json(view_with_roles(&state, &account).await?))
}

/// `PATCH /users/{id}`: change an account.
///
/// # Errors
///
/// Returns `404` for an invisible account, `403` when a non-administrator tries
/// to change privileged fields, `409` for a conflict, and `422` for invalid
/// input.
#[utoipa::path(
    patch,
    path = "/api/v1/users/{id}",
    operation_id = "updateUser",
    request_body = UpdateUser,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = UserView), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn update(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateUser>,
) -> Result<Json<UserView>, ApiError> {
    let target = resolve_target(&actor, &id)?;
    let is_admin = actor.allows(Permission::UserUpdate);

    if (changes.is_admin.is_some()
        || changes.role_ids.is_some()
        || changes.external_id.is_some()
        || changes.externally_managed.is_some())
        && !is_admin
    {
        return Err(ApiError::forbidden());
    }

    if is_admin {
        let existing = state.auth.find_user(target).await.map_err(ApiError::from)?;
        let target_is_root = state
            .access
            .is_root_admin(target)
            .await
            .map_err(ApiError::from)?;
        if target_is_root && !actor.is_root_admin() && target != actor.user_id {
            return Err(ApiError::forbidden());
        }
        if existing.id() == actor.user_id
            && changes.is_admin == Some(false)
            && !actor.is_root_admin()
        {
            return Err(ApiError::forbidden());
        }
    }

    if let Some(email) = changes.email {
        if is_admin {
            state
                .auth
                .change_email_as_admin(actor.audit(), target, &email)
                .await
                .map_err(ApiError::from)?;
        } else {
            return Err(ApiError::forbidden());
        }
    }
    if let Some(username) = changes.username {
        state
            .auth
            .change_username_as_admin(actor.audit(), target, &username)
            .await
            .map_err(ApiError::from)?;
    }
    if changes.is_admin.is_some()
        || changes.external_id.is_some()
        || changes.externally_managed.is_some()
    {
        if changes.externally_managed == Some(true) && changes.is_admin == Some(false) {
            // A demotion and lock in one request still applies both.
        }
        if let Some(is_admin_flag) = changes.is_admin {
            if is_admin_flag && !actor.allows(Permission::RoleAssign) && !actor.is_root_admin() {
                return Err(ApiError::forbidden());
            }
            state
                .auth
                .set_admin(actor.audit(), target, is_admin_flag)
                .await
                .map_err(ApiError::from)?;
        }
        if changes.external_id.is_some() || changes.externally_managed.is_some() {
            let existing = state.auth.find_user(target).await.map_err(ApiError::from)?;
            state
                .auth
                .set_external_identity(
                    actor.audit(),
                    target,
                    changes
                        .external_id
                        .or_else(|| existing.external_id().map(ToOwned::to_owned)),
                    changes
                        .externally_managed
                        .unwrap_or_else(|| existing.externally_managed()),
                )
                .await
                .map_err(ApiError::from)?;
        }
    }
    if let Some(role_ids) = changes.role_ids {
        actor.require(Permission::RoleAssign)?;
        for role_id in role_ids {
            let role_id: leaf_kernel::id::RoleId = role_id
                .parse()
                .map_err(|_| ApiError::bad_request("malformed role id"))?;
            state
                .access
                .assign_role(actor.audit(), target, role_id)
                .await
                .map_err(ApiError::from)?;
        }
    }

    let account = state.auth.find_user(target).await.map_err(ApiError::from)?;

    Ok(Json(view_with_roles(&state, &account).await?))
}

/// `DELETE /users/{id}`: remove an account.
///
/// # Errors
///
/// Returns `404` for an invisible account, `409` when the user still owns
/// servers, and `403` for a non-root administrator acting on a Root Admin.
#[utoipa::path(
    delete,
    path = "/api/v1/users/{id}",
    operation_id = "removeUser",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"), (status = 409, description = "owns servers"), (status = 404, description = "not found"))
)]
pub async fn remove(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let target = resolve_target(&actor, &id)?;
    if target == actor.user_id {
        return Err(DomainError::conflict("an administrator cannot delete themselves").into());
    }

    let is_admin = actor.allows(Permission::UserDelete);
    if !is_admin {
        return Err(ApiError::forbidden());
    }

    let target_is_root = state
        .access
        .is_root_admin(target)
        .await
        .map_err(ApiError::from)?;
    if target_is_root {
        if !actor.is_root_admin() {
            return Err(ApiError::forbidden());
        }
        if state
            .access
            .root_admin_count()
            .await
            .map_err(ApiError::from)?
            <= 1
        {
            return Err(DomainError::conflict("the last Root Admin cannot be deleted").into());
        }
    }

    let owned = state
        .servers
        .servers()
        .list_by_owner(target)
        .await
        .map_err(ApiError::from)?;
    if !owned.is_empty() {
        return Err(DomainError::conflict("the user still owns servers").into());
    }

    state
        .auth
        .delete_user(actor.audit(), target)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/{id}/password-reset-links`: send a password reset link.
///
/// # Errors
///
/// Returns `403` without `user reset-password` and `404` for an unknown
/// account.
#[utoipa::path(
    post,
    path = "/api/v1/users/{id}/password-reset-links",
    operation_id = "sendUserPasswordReset",
    params(("id" = String, description = "The resource id")),
    responses((status = 202, description = "queued"), (status = 404, description = "not found"))
)]
pub async fn send_reset_link(
    actor: Actor,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::UserResetPassword)?;
    let target = parse_id(&id)?;
    state
        .auth
        .request_email_verification(target)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::ACCEPTED)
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
    responses((status = 200, body = UserView), (status = 401, description = "no session"))
)]
pub async fn me(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<Json<UserView>, ApiError> {
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    let mut view = view_with_roles(&state, &account).await?;
    view.permissions = Some(user.permissions.names());

    Ok(Json(view))
}

/// `PATCH /users/me`: change the logged-in account's profile preferences.
///
/// # Errors
///
/// Returns `422` for invalid preference values.
#[utoipa::path(
    patch,
    path = "/api/v1/users/me",
    operation_id = "updateMe",
    request_body = UpdateSelf,
    responses((status = 200, body = UserView), (status = 422, description = "invalid"))
)]
pub async fn update_me(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(changes): Json<UpdateSelf>,
) -> Result<Json<UserView>, ApiError> {
    let existing = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;
    let profile = existing.profile();

    let appearance = match changes.appearance.as_deref() {
        Some("system") => Some(AppearanceMode::System),
        Some("light") => Some(AppearanceMode::Light),
        Some("dark") => Some(AppearanceMode::Dark),
        Some(other) => {
            return Err(
                DomainError::validation("appearance", format!("unknown mode `{other}`")).into(),
            );
        }
        None => profile.appearance(),
    };

    let avatar = match changes.avatar {
        Some(Some(image)) => {
            state
                .settings
                .assert_uploads_allowed()
                .await
                .map_err(ApiError::from)?;
            state
                .settings
                .validate_avatar(&image)
                .await
                .map_err(ApiError::from)?;
            Some(image)
        }
        Some(None) => None,
        None => profile.avatar().map(ToOwned::to_owned),
    };
    if let Some(language) = changes.language.as_deref() {
        let plugin_pack = state
            .extensions
            .language_packs()
            .iter()
            .any(|pack| pack.locale == language);
        if !leaf_kernel::language::is_supported_language(language) && !plugin_pack {
            return Err(DomainError::validation(
                "language",
                format!("no catalog for `{language}`"),
            )
            .into());
        }
    }
    let preferences = ProfilePreferences::with_extras(
        changes
            .display_name
            .or_else(|| profile.display_name().map(ToOwned::to_owned)),
        changes
            .language
            .or_else(|| profile.language().map(ToOwned::to_owned)),
        changes
            .timezone
            .or_else(|| profile.timezone().map(ToOwned::to_owned)),
        appearance,
        avatar,
        changes
            .customization
            .or_else(|| profile.customization().cloned()),
    )
    .map_err(ApiError::from)?;

    let account = state
        .auth
        .update_profile(user.id, preferences)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&account)))
}

/// `PUT /users/me/email`: change the email, requiring the current password.
///
/// # Errors
///
/// Returns `403` for a wrong password, `409` for a taken address, `422` for a
/// malformed one, and `429` past the rolling limit.
#[utoipa::path(
    put,
    path = "/api/v1/users/me/email",
    operation_id = "changeEmail",
    request_body = EmailChange,
    responses((status = 200, body = UserView), (status = 429, description = "throttled"))
)]
pub async fn change_email(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<EmailChange>,
) -> Result<Json<UserView>, ApiError> {
    state
        .auth
        .change_email(user.id, &request.current_password, &request.new_email)
        .await
        .map_err(ApiError::from)?;

    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&account)))
}

/// `PUT /users/me/username`: change the username, requiring the current
/// password.
///
/// # Errors
///
/// Returns `403` for a wrong password, `409` for a taken username, and `422`
/// for an invalid one.
#[utoipa::path(
    put,
    path = "/api/v1/users/me/username",
    operation_id = "changeUsername",
    request_body = UsernameChange,
    responses((status = 200, body = UserView), (status = 409, description = "taken"))
)]
pub async fn change_username(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<UsernameChange>,
) -> Result<Json<UserView>, ApiError> {
    state
        .auth
        .change_username(user.id, &request.current_password, &request.username)
        .await
        .map_err(ApiError::from)?;

    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&account)))
}

/// `GET /usernames/{username}/availability`: whether a username is free.
///
/// # Errors
///
/// Returns `422` for a malformed username.
#[utoipa::path(
    get,
    path = "/api/v1/usernames/{username}/availability",
    operation_id = "checkUsername",
    params(("username" = String, description = "The candidate username")),
    responses((status = 200, body = UsernameAvailability))
)]
pub async fn check_username(
    State(state): State<AppState>,
    Path(username): Path<String>,
) -> Result<Json<UsernameAvailability>, ApiError> {
    let _: Username = username.parse().map_err(ApiError::from)?;
    let taken = state
        .auth
        .find_by_username(&username)
        .await
        .map_err(ApiError::from)?
        .is_some();

    Ok(Json(UsernameAvailability { available: !taken }))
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
    responses((status = 204, description = "changed"), (status = 422, description = "refused"))
)]
pub async fn change_password(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    session: Session,
    Json(request): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    let keep = session
        .get::<leaf_kernel::id::SessionId>(http_core::SESSION_DEVICE_KEY)
        .await
        .ok()
        .flatten();
    state
        .auth
        .change_password_keeping_session(
            user.id,
            &request.current_password,
            &request.new_password,
            keep,
        )
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /sessions/password-resets`: request a password reset link.
///
/// The response is uniform whether or not the address exists.
///
/// # Errors
///
/// Propagates storage and mail failures.
#[utoipa::path(
    post,
    path = "/api/v1/sessions/password-resets",
    operation_id = "requestPasswordReset",
    request_body = ForgotPasswordRequest,
    responses((status = 202, description = "accepted"))
)]
pub async fn request_password_reset(
    State(state): State<AppState>,
    Json(request): Json<ForgotPasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .request_password_reset(&request.email)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::ACCEPTED)
}

/// `PUT /sessions/password-resets`: complete a password reset.
///
/// # Errors
///
/// Returns `409` for an expired or used token.
#[utoipa::path(
    put,
    path = "/api/v1/sessions/password-resets",
    operation_id = "completePasswordReset",
    request_body = ResetPasswordRequest,
    responses((status = 204, description = "reset"), (status = 409, description = "invalid token"))
)]
pub async fn complete_password_reset(
    State(state): State<AppState>,
    Json(request): Json<ResetPasswordRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .reset_password(&request.token, &request.new_password)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /users/me/email-verifications`: send a verification link.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/email-verifications",
    operation_id = "requestEmailVerification",
    responses((status = 202, description = "queued"))
)]
pub async fn request_email_verification(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .request_email_verification(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::ACCEPTED)
}

/// `POST /email-verifications`: complete email verification with a token.
///
/// # Errors
///
/// Returns `409` for an expired or used token.
#[utoipa::path(
    post,
    path = "/api/v1/email-verifications",
    operation_id = "verifyEmail",
    request_body = VerifyEmailRequest,
    responses((status = 204, description = "verified"), (status = 409, description = "invalid token"))
)]
pub async fn verify_email(
    State(state): State<AppState>,
    Json(request): Json<VerifyEmailRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .verify_email(&request.token)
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
    responses((status = 200, body = TotpActivationView), (status = 409, description = "refused"))
)]
pub async fn begin_two_factor(
    user: CurrentUser,
    _support: SupportGrantActive,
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

/// `POST /users/me/two-factor/verifications`: confirm activation, returning
/// the recovery codes once.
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
    responses((status = 200, body = RecoveryCodesView), (status = 422, description = "invalid code"))
)]
pub async fn confirm_two_factor(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<TotpCode>,
) -> Result<Json<RecoveryCodesView>, ApiError> {
    let recovery_codes = state
        .auth
        .confirm_totp_activation(user.id, &request.code)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(RecoveryCodesView { recovery_codes }))
}

/// `POST /users/me/two-factor/recovery-codes`: regenerate recovery codes.
///
/// # Errors
///
/// Returns `409` when 2FA is not active and `422` for an invalid code.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/two-factor/recovery-codes",
    operation_id = "regenerateRecoveryCodes",
    request_body = TotpCode,
    responses((status = 200, body = RecoveryCodesView), (status = 422, description = "invalid code"))
)]
pub async fn regenerate_recovery_codes(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<TotpCode>,
) -> Result<Json<RecoveryCodesView>, ApiError> {
    let recovery_codes = state
        .auth
        .regenerate_recovery_codes(user.id, &request.code)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(RecoveryCodesView { recovery_codes }))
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
    responses((status = 204, description = "disabled"), (status = 422, description = "invalid code"))
)]
pub async fn disable_two_factor(
    user: CurrentUser,
    _support: SupportGrantActive,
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

/// `POST /users/me/two-factor/email`: enable the emailed-code second factor.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    post,
    path = "/api/v1/users/me/two-factor/email",
    operation_id = "enableEmailTwoFactor",
    responses((status = 204, description = "enabled"))
)]
pub async fn enable_email_two_factor(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .enable_email_mfa(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /users/me/two-factor/email`: disable the emailed-code second
/// factor.
///
/// # Errors
///
/// Returns `422` for a code that does not verify when TOTP is also active.
#[utoipa::path(
    delete,
    path = "/api/v1/users/me/two-factor/email",
    operation_id = "disableEmailTwoFactor",
    request_body = TotpCode,
    responses((status = 204, description = "disabled"))
)]
pub async fn disable_email_two_factor(
    user: CurrentUser,
    _support: SupportGrantActive,
    State(state): State<AppState>,
    Json(request): Json<TotpCode>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .disable_email_mfa(user.id, &request.code)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// The account behind a session, when there is one.
async fn current_actor(state: &AppState, session: Session) -> Result<Option<Actor>, ApiError> {
    let id: Option<UserId> = session
        .get(http_core::SESSION_USER_KEY)
        .await
        .map_err(|_| ApiError::unauthorized())?;

    let Some(id) = id else {
        return Ok(None);
    };

    let permissions = state
        .access
        .permissions_of(id)
        .await
        .map_err(ApiError::from)?;

    Ok(Some(Actor {
        user_id: id,
        permissions,
        from_api_key: false,
        token_id: None,
        token_organization_id: None,
        audit: domain_audit::AuditContext::user(id),
    }))
}

/// The target of a user operation: an id or the alias `me`.
fn resolve_target(actor: &Actor, text: &str) -> Result<UserId, ApiError> {
    if text == "me" {
        return Ok(actor.user_id);
    }

    let target = parse_id(text)?;
    if target == actor.user_id {
        return Ok(target);
    }

    if actor.allows(Permission::UserView) || actor.allows(Permission::UserUpdate) {
        return Ok(target);
    }

    Err(DomainError::not_found("user").into())
}

fn view(user: &User) -> UserView {
    UserView {
        id: user.id().to_string(),
        email: user.email().as_str().to_owned(),
        username: user.username().map(ToString::to_string),
        is_admin: user.is_admin(),
        two_factor_active: user.totp_secret().is_some() || user.email_mfa_enabled(),
        email_verified: user.email_verified(),
        display_name: user.profile().display_name().map(ToOwned::to_owned),
        language: user.profile().language().map(ToOwned::to_owned),
        timezone: user.profile().timezone().map(ToOwned::to_owned),
        appearance: user.profile().appearance().map(|mode| match mode {
            AppearanceMode::System => "system".to_owned(),
            AppearanceMode::Light => "light".to_owned(),
            AppearanceMode::Dark => "dark".to_owned(),
        }),
        avatar: user.profile().avatar().map(ToOwned::to_owned),
        customization: user.profile().customization().cloned(),
        external_id: user.external_id().map(ToOwned::to_owned),
        externally_managed: user.externally_managed(),
        roles: Vec::new(),
        permissions: None,
    }
}

async fn view_with_roles(state: &AppState, user: &User) -> Result<UserView, ApiError> {
    let roles = state
        .access
        .roles_of(user.id())
        .await
        .map_err(ApiError::from)?;
    let mut view = view(user);
    view.roles = roles
        .into_iter()
        .map(|role| role.name().to_owned())
        .collect();
    view.is_admin = state
        .access
        .permissions_of(user.id())
        .await
        .map_err(ApiError::from)?
        .is_admin();

    Ok(view)
}

/// Parse a path id.
fn parse_id(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed id"))
}

/// The tower-session key recording the support grant token behind a support
/// session. It matches the key written by `http-sessions`.
const SUPPORT_ACCESS_TOKEN_KEY: &str = "support_access_token";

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

/// Build the user router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/users", route_get(list).post(register))
        .route(
            "/api/v1/users/external/{external_id}",
            route_get(get_by_external_id),
        )
        .route(
            "/api/v1/usernames/{username}/availability",
            route_get(check_username),
        )
        .route("/api/v1/users/me", route_get(me).patch(update_me))
        .route("/api/v1/users/me/email", route_put(change_email))
        .route("/api/v1/users/me/username", route_put(change_username))
        .route("/api/v1/users/me/password", route_put(change_password))
        .route(
            "/api/v1/users/me/email-verifications",
            route_post(request_email_verification),
        )
        .route("/api/v1/email-verifications", route_post(verify_email))
        .route(
            "/api/v1/sessions/password-resets",
            route_post(request_password_reset).put(complete_password_reset),
        )
        .route(
            "/api/v1/users/me/two-factor",
            route_post(begin_two_factor).delete(disable_two_factor),
        )
        .route(
            "/api/v1/users/me/two-factor/verifications",
            route_post(confirm_two_factor),
        )
        .route(
            "/api/v1/users/me/two-factor/recovery-codes",
            route_post(regenerate_recovery_codes),
        )
        .route(
            "/api/v1/users/me/two-factor/email",
            route_post(enable_email_two_factor).delete(disable_email_two_factor),
        )
        .route(
            "/api/v1/users/{id}",
            route_get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/users/{id}/password-reset-links",
            route_post(send_reset_link),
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
            get_by_external_id,
            update,
            remove,
            send_reset_link,
            me,
            update_me,
            change_email,
            change_username,
            check_username,
            change_password,
            request_password_reset,
            complete_password_reset,
            request_email_verification,
            verify_email,
            begin_two_factor,
            confirm_two_factor,
            regenerate_recovery_codes,
            disable_two_factor,
            enable_email_two_factor,
            disable_email_two_factor
        ),
        components(schemas(
            UserView,
            RegisterRequest,
            UpdateUser,
            UpdateSelf,
            PasswordChange,
            EmailChange,
            UsernameChange,
            TotpCode,
            TotpActivationView,
            RecoveryCodesView,
            ForgotPasswordRequest,
            ResetPasswordRequest,
            VerifyEmailRequest,
            UsernameAvailability
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}

/// Distinguish an absent field from an explicit `null` in a JSON body.
#[allow(clippy::option_option)]
fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}
