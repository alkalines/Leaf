//! `/extensions` and `/extensions/hub`: extension management, hub browsing,
//! and active extension point contributions.

mod extensions;
mod hub;
mod points;

use axum::Router;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use domain_access::Permission;
use domain_extensions::ExtensionHubConfig;
use http_core::{Actor, ApiError, AppState};

pub use extensions::{
    ArchiveQuery, ExtensionListQuery, ExtensionSettingFieldView, ExtensionSettingsFormView,
    ExtensionStatusView, ExtensionView, InstallFromUrlRequest, ReorderExtensionsRequest,
    SaveExtensionSettingsRequest,
};
pub use hub::{HubExtensionView, HubQueryParams};
pub use points::{AdminScreenView, ExtensionPointsView, LanguagePackView, RenderHookView};

/// Whether the caller may read extension administration.
fn require_read(actor: &Actor) -> Result<(), ApiError> {
    if actor.allows(Permission::ExtensionList) || actor.allows(Permission::ExtensionView) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

/// The hub endpoint and credentials from the current panel settings.
fn hub_config(state: &AppState) -> Result<ExtensionHubConfig, ApiError> {
    let settings = state.settings.current_panel_settings();
    let token = match settings.extension_hub_token() {
        Some(ciphertext) => Some(state.cipher.decrypt(ciphertext).map_err(ApiError::from)?),
        None => None,
    };
    Ok(ExtensionHubConfig {
        base_url: settings.extension_hub_url().to_owned(),
        username: settings.extension_hub_username().to_owned(),
        token,
    })
}

/// Record an administrative extension action in the activity log.
async fn record_activity(
    state: &AppState,
    actor: &Actor,
    event: &str,
    extension: &str,
    properties: serde_json::Value,
) -> Result<(), ApiError> {
    let mut properties = properties;
    match properties.as_object_mut() {
        Some(map) => {
            map.insert(
                "extension".to_owned(),
                serde_json::Value::String(extension.to_owned()),
            );
        }
        None => {
            properties = serde_json::json!({ "extension": extension });
        }
    }
    state
        .activity
        .record(
            app_operations::ActivityDraft::new(
                event,
                vec![app_operations::ActivitySubject::user(actor.user_id)],
            )
            .with_actor(actor.user_id)
            .with_properties(properties),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(())
}

/// Build the extensions router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/extensions", route_get(extensions::list_extensions))
        .route(
            "/api/v1/extensions/import",
            route_post(extensions::import_extension),
        )
        .route(
            "/api/v1/extensions/install",
            route_post(extensions::install_extension),
        )
        .route(
            "/api/v1/extensions/order",
            route_put(extensions::reorder_extensions),
        )
        .route("/api/v1/extensions/points", route_get(points::list_points))
        .route("/api/v1/extensions/hub", route_get(hub::browse_hub))
        .route("/api/v1/extensions/hub/search", route_get(hub::search_hub))
        .route(
            "/api/v1/extensions/hub/{id}/install",
            route_post(hub::install_hub_extension),
        )
        .route(
            "/api/v1/extensions/hub/{id}/update",
            route_post(hub::update_hub_extension),
        )
        .route(
            "/api/v1/extensions/{id}",
            route_get(extensions::get_extension).delete(extensions::uninstall_extension),
        )
        .route(
            "/api/v1/extensions/{id}/enable",
            route_post(extensions::enable_extension),
        )
        .route(
            "/api/v1/extensions/{id}/disable",
            route_post(extensions::disable_extension),
        )
        .route(
            "/api/v1/extensions/{id}/update",
            route_post(extensions::update_extension),
        )
        .route(
            "/api/v1/extensions/{id}/update-from-source",
            route_post(extensions::update_extension_from_source),
        )
        .route(
            "/api/v1/extensions/{id}/settings",
            route_get(extensions::get_extension_settings).put(extensions::save_extension_settings),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            extensions::list_extensions,
            extensions::get_extension,
            extensions::import_extension,
            extensions::install_extension,
            extensions::enable_extension,
            extensions::disable_extension,
            extensions::update_extension,
            extensions::uninstall_extension,
            extensions::update_extension_from_source,
            extensions::reorder_extensions,
            extensions::get_extension_settings,
            extensions::save_extension_settings,
            hub::browse_hub,
            hub::search_hub,
            hub::install_hub_extension,
            hub::update_hub_extension,
            points::list_points,
        ),
        components(schemas(
            extensions::ExtensionView,
            extensions::ExtensionStatusView,
            extensions::ExtensionSettingFieldView,
            extensions::ExtensionSettingsFormView,
            extensions::InstallFromUrlRequest,
            extensions::ReorderExtensionsRequest,
            extensions::SaveExtensionSettingsRequest,
            hub::HubExtensionView,
            points::ExtensionPointsView,
            points::AdminScreenView,
            points::LanguagePackView,
            points::RenderHookView,
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
