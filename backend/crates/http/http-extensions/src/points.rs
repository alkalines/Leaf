//! Active extension point contributions: administrative screens, language
//! packs, and render hooks.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use http_core::{Actor, ApiError, AppState};
use serde::Serialize;
use utoipa::ToSchema;

/// One administrative screen contributed by an extension.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AdminScreenView {
    /// Stable identifier within the extension.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Route under the panel.
    pub route: String,
    /// Optional static asset bundle relative to the extension directory.
    pub asset_bundle: Option<String>,
    /// Optional permission required to view the screen.
    pub required_permission: Option<String>,
}

/// One resolved language pack contributed by an extension.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LanguagePackView {
    /// BCP 47 locale code.
    pub locale: String,
    /// Translation keys mapped to their text.
    pub keys: BTreeMap<String, String>,
}

/// One render hook contribution.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RenderHookView {
    /// Target hook position.
    pub position: String,
    /// Content rendered at that position.
    pub content: String,
}

/// Every active extension contribution the interface consumes directly.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionPointsView {
    /// Administrative screens contributed by enabled extensions.
    pub admin_screens: Vec<AdminScreenView>,
    /// Language packs contributed by enabled extensions.
    pub language_packs: Vec<LanguagePackView>,
    /// Render hook content contributed by enabled extensions.
    pub render_hooks: Vec<RenderHookView>,
}

/// `GET /extensions/points`: active extension point contributions.
///
/// # Errors
///
/// Returns `401` without a session or API key.
#[utoipa::path(
    get,
    path = "/api/v1/extensions/points",
    operation_id = "listExtensionPoints",
    responses(
        (status = 200, body = ExtensionPointsView),
        (status = 401, description = "no session")
    )
)]
pub async fn list_points(
    _actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<ExtensionPointsView>, ApiError> {
    let registry = &state.extensions;
    Ok(Json(ExtensionPointsView {
        admin_screens: registry
            .admin_screens()
            .into_iter()
            .map(|screen| AdminScreenView {
                id: screen.id,
                title: screen.title,
                route: screen.route,
                asset_bundle: screen.asset_bundle,
                required_permission: screen.required_permission,
            })
            .collect(),
        language_packs: registry
            .language_packs()
            .into_iter()
            .map(|pack| LanguagePackView {
                locale: pack.locale,
                keys: pack.keys,
            })
            .collect(),
        render_hooks: registry
            .render_hooks()
            .into_iter()
            .map(|hook| RenderHookView {
                position: hook.position.as_str().to_owned(),
                content: hook.content,
            })
            .collect(),
    }))
}
