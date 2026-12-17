//! `/branding` and `/settings`: installation branding, themes, and the public
//! unauthenticated branding subset.

use axum::extract::State;
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_access::Permission;
use domain_settings::{AvatarProviderSetting, ThemeMode};
use http_core::{Actor, ApiError, AppState, CurrentUser};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What an administrator patches about the branding settings.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct BrandingUpdate {
    /// The site name.
    pub site_name: Option<String>,
    /// A logo asset (data URI), or an explicit null to clear it.
    // The nested option is the wire contract: absent leaves it alone, null clears.
    #[allow(clippy::option_option)]
    #[serde(default, deserialize_with = "double_option")]
    pub logo: Option<Option<String>>,
    /// A favicon asset (data URI), or an explicit null to clear it.
    #[allow(clippy::option_option)]
    #[serde(default, deserialize_with = "double_option")]
    pub favicon: Option<Option<String>>,
    /// The primary color (`#rrggbb`).
    pub primary_color: Option<String>,
    /// The accent color (`#rrggbb`).
    pub accent_color: Option<String>,
    /// The installation default theme.
    pub default_theme: Option<String>,
    /// Whether light mode is offered.
    pub light_enabled: Option<bool>,
    /// Whether dark mode is offered.
    pub dark_enabled: Option<bool>,
    /// A forced theme, or an explicit null to stop forcing one.
    #[allow(clippy::option_option)]
    #[serde(default, deserialize_with = "double_option")]
    pub forced_theme: Option<Option<String>>,
    /// Whether the attribution footer is shown.
    pub attribution_visible: Option<bool>,
    /// The avatar provider: `initials`, `gravatar`, or `uploads`.
    pub avatar_provider: Option<String>,
}

/// The full branding settings as the admin screen renders them.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BrandingView {
    /// The site name.
    pub site_name: String,
    /// The logo asset, when set.
    pub logo: Option<String>,
    /// The favicon asset, when set.
    pub favicon: Option<String>,
    /// The primary color.
    pub primary_color: String,
    /// The accent color.
    pub accent_color: String,
    /// The installation default theme.
    pub default_theme: String,
    /// Whether light mode is offered.
    pub light_enabled: bool,
    /// Whether dark mode is offered.
    pub dark_enabled: bool,
    /// The forced theme, when pinned.
    pub forced_theme: Option<String>,
    /// Whether the attribution footer is shown.
    pub attribution_visible: bool,
    /// The avatar provider.
    pub avatar_provider: String,
}

/// The footer attribution, always carrying text and URL even when hidden.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AttributionView {
    /// The attribution text.
    pub text: String,
    /// The repository it links to.
    pub url: String,
    /// Whether the footer renders it.
    pub visible: bool,
}

/// The unauthenticated branding subset rendered before sign-in.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicBrandingView {
    /// The site name.
    pub site_name: String,
    /// The logo asset, when set.
    pub logo: Option<String>,
    /// The favicon asset, when set.
    pub favicon: Option<String>,
    /// The primary color.
    pub primary_color: String,
    /// The accent color.
    pub accent_color: String,
    /// The installation default theme.
    pub default_theme: String,
    /// Whether light mode is offered.
    pub light_enabled: bool,
    /// Whether dark mode is offered.
    pub dark_enabled: bool,
    /// The forced theme, when pinned.
    pub forced_theme: Option<String>,
    /// The attribution metadata, present even when hidden.
    pub attribution: AttributionView,
}

/// The resolved theme for the caller.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ThemeView {
    /// `system`, `light`, or `dark`.
    pub theme: String,
}

/// `GET /branding`: the unauthenticated branding subset.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/branding",
    operation_id = "getPublicBranding",
    responses((status = 200, body = PublicBrandingView))
)]
pub async fn public_branding(
    State(state): State<AppState>,
) -> Result<Json<PublicBrandingView>, ApiError> {
    let branding = state
        .settings
        .public_branding()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(PublicBrandingView {
        site_name: branding.site_name,
        logo: branding.logo,
        favicon: branding.favicon,
        primary_color: branding.primary_color,
        accent_color: branding.accent_color,
        default_theme: branding.default_theme.as_str().to_owned(),
        light_enabled: branding.light_enabled,
        dark_enabled: branding.dark_enabled,
        forced_theme: branding.forced_theme.map(|mode| mode.as_str().to_owned()),
        attribution: AttributionView {
            text: branding.attribution.text,
            url: branding.attribution.url,
            visible: branding.attribution.visible,
        },
    }))
}

/// `GET /settings/branding`: the full branding settings.
///
/// # Errors
///
/// Returns `403` without `settings view` or `settings list`.
#[utoipa::path(
    get,
    path = "/api/v1/settings/branding",
    operation_id = "getBranding",
    responses((status = 200, body = BrandingView), (status = 403, description = "refused"))
)]
pub async fn get_branding(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<BrandingView>, ApiError> {
    require_read(&actor)?;
    let branding = state.settings.branding().await.map_err(ApiError::from)?;

    Ok(Json(branding_view(&branding)))
}

/// `PATCH /settings/branding`: change the branding settings.
///
/// # Errors
///
/// Returns `403` without `settings update`, `422` for an invalid color, asset,
/// or theme, and propagates storage failures.
#[utoipa::path(
    patch,
    path = "/api/v1/settings/branding",
    operation_id = "updateBranding",
    request_body = BrandingUpdate,
    responses((status = 200, body = BrandingView), (status = 403, description = "refused"), (status = 422, description = "invalid"))
)]
pub async fn update_branding(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<BrandingUpdate>,
) -> Result<Json<BrandingView>, ApiError> {
    actor.require(Permission::SettingsUpdate)?;

    let default_theme = match request.default_theme.as_deref() {
        Some(text) => Some(parse_theme("default_theme", text)?),
        None => None,
    };
    let forced_theme = match request.forced_theme {
        Some(Some(text)) => Some(Some(parse_theme("forced_theme", &text)?)),
        Some(None) => Some(None),
        None => None,
    };
    let avatar_provider = match request.avatar_provider.as_deref() {
        Some(text) => Some(
            text.parse::<AvatarProviderSetting>()
                .map_err(ApiError::from)?,
        ),
        None => None,
    };

    let branding = state
        .settings
        .set_branding(app_settings::BrandingChanges {
            site_name: request.site_name,
            logo: request.logo,
            favicon: request.favicon,
            primary_color: request.primary_color,
            accent_color: request.accent_color,
            default_theme,
            light_enabled: request.light_enabled,
            dark_enabled: request.dark_enabled,
            forced_theme,
            attribution_visible: request.attribution_visible,
            avatar_provider,
        })
        .await
        .map_err(ApiError::from)?;

    Ok(Json(branding_view(&branding)))
}

/// `GET /settings/theme`: the appearance mode to apply for the caller.
///
/// The forced theme wins over the caller's saved preference, which wins over
/// the installation default; a disabled mode falls back to an enabled one.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/settings/theme",
    operation_id = "getEffectiveTheme",
    responses((status = 200, body = ThemeView))
)]
pub async fn effective_theme(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<ThemeView>, ApiError> {
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;
    let preference = account.profile().appearance().map(|mode| match mode {
        domain_users::AppearanceMode::System => ThemeMode::System,
        domain_users::AppearanceMode::Light => ThemeMode::Light,
        domain_users::AppearanceMode::Dark => ThemeMode::Dark,
    });
    let theme = state
        .settings
        .effective_theme(preference)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ThemeView {
        theme: theme.as_str().to_owned(),
    }))
}

fn require_read(actor: &Actor) -> Result<(), ApiError> {
    if actor.allows(Permission::SettingsView) || actor.allows(Permission::SettingsList) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

fn parse_theme(field: &'static str, text: &str) -> Result<ThemeMode, ApiError> {
    match text.trim() {
        "system" => Ok(ThemeMode::System),
        "light" => Ok(ThemeMode::Light),
        "dark" => Ok(ThemeMode::Dark),
        other => Err(leaf_kernel::error::DomainError::validation(
            field,
            format!("unknown theme `{other}`"),
        )
        .into()),
    }
}

fn branding_view(branding: &app_settings::BrandingView) -> BrandingView {
    BrandingView {
        site_name: branding.site_name.clone(),
        logo: branding.logo.clone(),
        favicon: branding.favicon.clone(),
        primary_color: branding.primary_color.clone(),
        accent_color: branding.accent_color.clone(),
        default_theme: branding.default_theme.as_str().to_owned(),
        light_enabled: branding.light_enabled,
        dark_enabled: branding.dark_enabled,
        forced_theme: branding.forced_theme.map(|mode| mode.as_str().to_owned()),
        attribution_visible: branding.attribution_visible,
        avatar_provider: branding.avatar_provider.as_str().to_owned(),
    }
}

/// Deserialize an absent field as `None` and an explicit `null` as
/// `Some(None)`, so a patch can clear a nullable field.
#[allow(clippy::option_option)]
fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

/// Build the settings router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/branding", route_get(public_branding))
        .route(
            "/api/v1/settings/branding",
            route_get(get_branding).patch(update_branding),
        )
        .route("/api/v1/settings/theme", route_get(effective_theme))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(public_branding, get_branding, update_branding, effective_theme),
        components(schemas(
            BrandingUpdate,
            BrandingView,
            AttributionView,
            PublicBrandingView,
            ThemeView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
