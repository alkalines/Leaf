//! `/servers/{id}/notification-preferences`: per-server notification
//! preferences for the signed-in user.

use axum::extract::{Path, State};
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_notifications::NotificationPreference;
use http_core::{Actor, ApiError, AppState};
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One user's notification preferences for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct NotificationPreferenceView {
    /// Whether manual backup completions notify the user.
    pub manual_backup: bool,
    /// Whether scheduled backup completions notify the user.
    pub scheduled_backup: bool,
}

/// What the user posts to change their preferences for one server.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, ToSchema)]
pub struct UpdateNotificationPreference {
    /// Whether manual backup completions notify the user.
    pub manual_backup: bool,
    /// Whether scheduled backup completions notify the user.
    pub scheduled_backup: bool,
}

fn view(preference: &NotificationPreference) -> NotificationPreferenceView {
    NotificationPreferenceView {
        manual_backup: preference.manual_backup_notifications(),
        scheduled_backup: preference.scheduled_backup_notifications(),
    }
}

/// `GET /servers/{id}/notification-preferences`: the caller's preferences for
/// one server, defaulting to both disabled.
///
/// # Errors
///
/// Returns `404` when the server does not exist or is invisible to the caller.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/notification-preferences",
    operation_id = "getServerNotificationPreferences",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = NotificationPreferenceView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn get_preferences(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NotificationPreferenceView>, ApiError> {
    let server_id: ServerId = id.parse().map_err(ApiError::from)?;
    let (server, _) = actor.server_access(&state, server_id).await?;
    let preference = state
        .notifications
        .preferences(actor.user_id, server.id())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&preference)))
}

/// `PUT /servers/{id}/notification-preferences`: replace the caller's
/// preferences for one server.
///
/// # Errors
///
/// Returns `404` when the server does not exist or is invisible to the caller.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/notification-preferences",
    operation_id = "updateServerNotificationPreferences",
    request_body = UpdateNotificationPreference,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = NotificationPreferenceView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn update_preferences(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateNotificationPreference>,
) -> Result<Json<NotificationPreferenceView>, ApiError> {
    let server_id: ServerId = id.parse().map_err(ApiError::from)?;
    let (server, _) = actor.server_access(&state, server_id).await?;
    let preference = state
        .notifications
        .update_preferences(
            actor.user_id,
            server.id(),
            request.manual_backup,
            request.scheduled_backup,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&preference)))
}

/// Build the notifications router.
pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/servers/{id}/notification-preferences",
        route_get(get_preferences).put(update_preferences),
    )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(get_preferences, update_preferences),
        components(schemas(NotificationPreferenceView, UpdateNotificationPreference))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
