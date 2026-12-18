//! `/server-permissions`: the server permission catalog, grouped by area.

use app_access::SubuserService;
use axum::extract::State;
use axum::{Json, Router};
use http_core::{Actor, AppState};
use serde::Serialize;
use utoipa::ToSchema;

/// One area of the server permission catalog.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerPermissionGroupView {
    /// The area name, such as `control` or `file`.
    pub area: String,
    /// The permission strings in this area.
    pub permissions: Vec<String>,
}

/// The server permission catalog, grouped by area.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerPermissionCatalogView {
    /// Every area and its permissions.
    pub groups: Vec<ServerPermissionGroupView>,
}

/// `GET /server-permissions`: the server permission catalog.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/server-permissions",
    operation_id = "listServerPermissions",
    responses((status = 200, body = ServerPermissionCatalogView), (status = 401, description = "no session"))
)]
pub async fn catalog(
    _actor: Actor,
    State(state): State<AppState>,
) -> Json<ServerPermissionCatalogView> {
    let mut groups: Vec<ServerPermissionGroupView> = SubuserService::catalog()
        .into_iter()
        .map(|(area, permissions)| ServerPermissionGroupView {
            area: area.as_str().to_owned(),
            permissions: permissions
                .iter()
                .map(|permission| permission.as_str().to_owned())
                .collect(),
        })
        .collect();
    for permission in state.extensions.subuser_permissions() {
        let area = permission
            .name
            .split_once('.')
            .map_or("extension", |(area, _)| area)
            .to_owned();
        if let Some(group) = groups.iter_mut().find(|group| group.area == area) {
            group.permissions.push(permission.name);
        } else {
            groups.push(ServerPermissionGroupView {
                area,
                permissions: vec![permission.name],
            });
        }
    }

    Json(ServerPermissionCatalogView { groups })
}

/// Build the server permission catalog router.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/server-permissions", axum::routing::get(catalog))
}
