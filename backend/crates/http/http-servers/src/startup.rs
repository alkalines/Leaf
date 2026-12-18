//! `/servers/{id}/startup`: startup selection, variable editing, and image
//! restriction.

use crate::{actor_for_server, parse_server};
use app_servers::{StartupError, StartupSettings, StartupVariable};
use axum::extract::{Path, State};
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use http_core::{ApiError, AppState, CurrentUser};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::EggId;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One startup variable as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StartupVariableView {
    /// Environment variable name.
    pub env_variable: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// The server's current value.
    pub value: String,
    /// The egg's default value.
    pub default_value: String,
    /// Validation rules.
    pub rules: Vec<String>,
    /// Whether the variable is required.
    pub required: bool,
    /// Whether users may view the value.
    pub user_viewable: bool,
    /// Whether users may edit the value.
    pub user_editable: bool,
    /// Sort order.
    pub sort_order: i32,
}

/// A server's startup settings as the API renders them.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StartupView {
    /// The egg the server uses, when any.
    pub egg_id: Option<String>,
    /// The currently selected Docker image.
    pub image: String,
    /// The images the egg allows.
    pub images: Vec<String>,
    /// The selected startup command.
    pub startup: Option<String>,
    /// The startup commands the egg allows.
    pub startup_commands: Vec<String>,
    /// The startup command with placeholders resolved for display.
    pub resolved_startup: String,
    /// The user-viewable variables.
    pub variables: Vec<StartupVariableView>,
}

/// What a caller posts to change one startup variable.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateStartupVariableRequest {
    /// Environment variable name.
    #[serde(alias = "env_variable")]
    pub key: String,
    /// The new value.
    pub value: String,
}

/// What a caller posts to change the Docker image.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateDockerImageRequest {
    /// One of the egg's images.
    #[serde(alias = "image")]
    pub docker_image: String,
}

/// What a caller posts to select a startup command or change the egg.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateStartupCommandRequest {
    /// One of the egg's startup commands.
    #[serde(default)]
    pub startup: Option<String>,
    /// The egg to switch to; requires an administrator.
    #[serde(default)]
    pub egg_id: Option<String>,
    /// Whether matching variable values carry over when changing the egg.
    #[serde(default)]
    pub preserve_variables: bool,
}

fn startup_error(error: StartupError) -> ApiError {
    match error {
        StartupError::Domain(error) => ApiError::from(error),
        StartupError::NotEditable(_) => ApiError::bad_request("the variable is not user-editable"),
    }
}

fn view(settings: &StartupSettings) -> StartupView {
    StartupView {
        egg_id: settings.egg_id.map(|id| id.to_string()),
        image: settings.image.clone(),
        images: settings.images.clone(),
        startup: settings.startup.clone(),
        startup_commands: settings.startup_commands.clone(),
        resolved_startup: settings.resolved_startup.clone(),
        variables: settings.variables.iter().map(variable_view).collect(),
    }
}

fn variable_view(variable: &StartupVariable) -> StartupVariableView {
    StartupVariableView {
        env_variable: variable.env_variable.clone(),
        name: variable.name.clone(),
        description: variable.description.clone(),
        value: variable.value.clone(),
        default_value: variable.default_value.clone(),
        rules: variable.rules.clone(),
        required: variable.required,
        user_viewable: variable.user_viewable,
        user_editable: variable.user_editable,
        sort_order: variable.sort_order,
    }
}

/// `GET /servers/{id}/startup`: images, resolved command, and viewable
/// variables.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without `startup read`.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/startup",
    operation_id = "getServerStartup",
    params(("id" = String, description = "The server id")),
    responses(
        (status = 200, body = StartupView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn get_startup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<StartupView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    let settings = state
        .startup
        .settings(actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&settings)))
}

/// `PATCH /servers/{id}/startup`: select one of the egg's startup commands,
/// or change the egg when an administrator supplies `egg_id`.
///
/// # Errors
///
/// Returns `403` without `startup update` (or `server update` when changing
/// the egg), `404` for an unknown egg, `409` in a conflict state, and `422`
/// for a command outside the egg's commands or a preserved value the new
/// egg's rules refuse.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}/startup",
    operation_id = "updateServerStartup",
    request_body = UpdateStartupCommandRequest,
    params(("id" = String, description = "The server id")),
    responses(
        (status = 200, body = StartupView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 409, description = "conflict"),
        (status = 422, description = "validation")
    )
)]
pub async fn update_startup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateStartupCommandRequest>,
) -> Result<Json<StartupView>, ApiError> {
    let id = parse_server(&id)?;
    if let Some(egg_id) = request.egg_id.as_deref() {
        user.require(domain_access::Permission::ServerUpdate)?;
        if request.startup.is_some() {
            return Err(DomainError::validation(
                "startup",
                "cannot be combined with an egg change",
            )
            .into());
        }
        let egg_id: EggId = egg_id
            .parse()
            .map_err(|_| ApiError::bad_request("malformed egg id"))?;
        let (_, actor) = actor_for_server(
            &state,
            user.id,
            user.permissions,
            user.is_admin,
            user.access_token,
            id,
            &[],
        )
        .await?;
        let settings = state
            .startup
            .change_egg(actor, id, egg_id, request.preserve_variables)
            .await
            .map_err(startup_error)?;
        return Ok(Json(view(&settings)));
    }
    let startup = request
        .startup
        .as_deref()
        .ok_or_else(|| ApiError::from(DomainError::validation("startup", "blank")))?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    let settings = state
        .startup
        .update_startup(actor, id, startup)
        .await
        .map_err(startup_error)?;
    Ok(Json(view(&settings)))
}

/// `PUT /servers/{id}/startup/variable`: change a user-editable variable.
///
/// # Errors
///
/// Returns `400` for a variable that is not user-editable, `403` without
/// `startup update`, `409` in a conflict state, and `422` when a rule rejects
/// the value.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/startup/variable",
    operation_id = "updateServerStartupVariable",
    request_body = UpdateStartupVariableRequest,
    params(("id" = String, description = "The server id")),
    responses(
        (status = 200, body = StartupView),
        (status = 400, description = "variable is read-only"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 409, description = "conflict"),
        (status = 422, description = "validation")
    )
)]
pub async fn update_variable(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateStartupVariableRequest>,
) -> Result<Json<StartupView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    let settings = state
        .startup
        .update_variable(actor, id, &request.key, &request.value)
        .await
        .map_err(startup_error)?;
    Ok(Json(view(&settings)))
}

/// `POST /servers/{id}/startup/docker-image`: select one of the egg's images.
///
/// # Errors
///
/// Returns `403` without `startup docker-image`, `409` in a conflict state, and
/// `422` for an image outside the egg's images.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/startup/docker-image",
    operation_id = "updateServerDockerImage",
    request_body = UpdateDockerImageRequest,
    params(("id" = String, description = "The server id")),
    responses(
        (status = 200, body = StartupView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 409, description = "conflict"),
        (status = 422, description = "validation")
    )
)]
pub async fn update_image(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateDockerImageRequest>,
) -> Result<Json<StartupView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.access_token,
        id,
        &[],
    )
    .await?;
    let settings = state
        .startup
        .update_image(actor, id, &request.docker_image)
        .await
        .map_err(startup_error)?;
    Ok(Json(view(&settings)))
}

/// Build the startup router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/servers/{id}/startup",
            route_get(get_startup).patch(update_startup),
        )
        .route(
            "/api/v1/servers/{id}/startup/variable",
            route_put(update_variable),
        )
        .route(
            "/api/v1/servers/{id}/startup/docker-image",
            route_post(update_image),
        )
}
