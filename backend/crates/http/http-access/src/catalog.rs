//! `/permissions`: the server permission catalog, grouped by area.

use app_access::SubuserService;
use axum::extract::State;
use axum::{Json, Router};
use http_core::{AppState, CurrentUser};
use serde::Serialize;
use utoipa::ToSchema;

/// One area of the server permission catalog.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionGroupView {
    /// The area name, such as `control` or `file`.
    pub area: String,
    /// The permission strings in this area.
    pub permissions: Vec<String>,
}

/// The server permission catalog, grouped by area.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PermissionCatalogView {
    /// Every area and its permissions.
    pub groups: Vec<PermissionGroupView>,
}

/// `GET /permissions`: the server permission catalog.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/permissions",
    operation_id = "listServerPermissions",
    responses((status = 200, body = PermissionCatalogView), (status = 401, description = "no session"))
)]
pub async fn catalog(
    CurrentUser { .. }: CurrentUser,
    State(_state): State<AppState>,
) -> Json<PermissionCatalogView> {
    let groups = SubuserService::catalog()
        .into_iter()
        .map(|(area, permissions)| PermissionGroupView {
            area: area.as_str().to_owned(),
            permissions: permissions
                .iter()
                .map(|permission| permission.as_str().to_owned())
                .collect(),
        })
        .collect();

    Json(PermissionCatalogView { groups })
}

/// Build the catalog router.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/permissions", axum::routing::get(catalog))
}
