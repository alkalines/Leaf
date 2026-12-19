//! `/branding` and `/settings`: installation branding, themes, runtime panel
//! settings, and the public unauthenticated branding subset.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::extract::State;
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_access::Permission;
use domain_settings::{AvatarProviderSetting, ThemeMode};
use domain_settings::{
    DisplayUnits, DisplayWidth, MailNotificationsUpdate, NavigationLayout, PanelSettingsUpdate,
    PortRange, RateLimitActionSetting, RateLimitSetting,
};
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
    /// The installation default language.
    pub default_language: String,
    /// Whether light mode is offered.
    pub light_enabled: bool,
    /// Whether dark mode is offered.
    pub dark_enabled: bool,
    /// The forced theme, when pinned.
    pub forced_theme: Option<String>,
    /// The attribution metadata, present even when hidden.
    pub attribution: AttributionView,
    /// How wide the panel layout is rendered.
    pub display_width: String,
    /// Where the primary navigation is placed.
    pub navigation_layout: String,
}

/// The resolved theme for the caller.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ThemeView {
    /// `system`, `light`, or `dark`.
    pub theme: String,
}

/// A port range update.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
pub struct PortRangeUpdate {
    /// The first port.
    pub start: u16,
    /// The last port.
    pub end: u16,
}

/// Mail notification toggle updates.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct MailNotificationsUpdateDto {
    /// Master toggle.
    pub enabled: Option<bool>,
    /// Account-created toggle.
    pub account_created: Option<bool>,
    /// Subuser-added toggle.
    pub subuser_added: Option<bool>,
    /// Subuser-removed toggle.
    pub subuser_removed: Option<bool>,
    /// Install-completed toggle.
    pub install_completed: Option<bool>,
    /// Reinstall-completed toggle.
    pub reinstall_completed: Option<bool>,
    /// Backup-completed toggle.
    pub backup_completed: Option<bool>,
    /// Restore-completed toggle.
    pub restore_completed: Option<bool>,
    /// Restore-failed toggle.
    pub restore_failed: Option<bool>,
}

/// One action's rate limit update.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
pub struct RateLimitUpdate {
    /// How many requests are allowed in the period.
    pub limit: u32,
    /// The rolling window, in seconds.
    pub period_seconds: u64,
}

/// What an administrator changes about the runtime panel settings.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdatePanelSettings {
    /// `binary` or `decimal`.
    pub display_units: Option<String>,
    /// `normal` or `wide`.
    pub display_width: Option<String>,
    /// `side` or `top`.
    pub navigation_layout: Option<String>,
    /// The installation default language.
    pub default_language: Option<String>,
    /// Whether clients may add allocations.
    pub client_allocations_enabled: Option<bool>,
    /// Whether clients may manage databases.
    pub client_databases_enabled: Option<bool>,
    /// Whether clients may pick a random database host and generate a missing
    /// name.
    pub client_databases_allow_random: Option<bool>,
    /// Whether clients may create allocations.
    pub allocation_creation_enabled: Option<bool>,
    /// The client allocation port range.
    pub allocation_port_range: Option<PortRangeUpdate>,
    /// Whether owners may edit server descriptions.
    pub editable_server_descriptions: Option<bool>,
    /// The file edit limit, in bytes.
    pub file_edit_limit_bytes: Option<u64>,
    /// The transfer batch timeout, in minutes.
    pub transfer_batch_timeout_minutes: Option<u32>,
    /// The backup throttle limit.
    pub backup_throttle_limit: Option<u32>,
    /// The backup throttle period, in minutes.
    pub backup_throttle_period_minutes: Option<u32>,
    /// Whether captcha is enabled.
    pub captcha_enabled: Option<bool>,
    /// The captcha provider.
    pub captcha_provider: Option<String>,
    /// Mail notification toggles.
    pub mail_notifications: Option<MailNotificationsUpdateDto>,
    /// Activity retention, in days.
    pub activity_retention_days: Option<u32>,
    /// Whether server feeds hide administrator actions.
    pub activity_hide_admin: Option<bool>,
    /// Webhook retention, in days.
    pub webhook_retention_days: Option<u32>,
    /// Webhook timeout, in seconds.
    pub webhook_timeout_seconds: Option<u32>,
    /// Per-action rate limits keyed by action name.
    pub rate_limits: Option<BTreeMap<String, RateLimitUpdate>>,
    /// Whether the dashboard shows update controls.
    pub dashboard_update_entry: Option<bool>,
    /// Extension safe mode.
    pub extension_safe_mode: Option<bool>,
    /// Extension development mode.
    pub extension_development_mode: Option<bool>,
    /// Extension import size limit, in bytes.
    pub extension_import_size_limit_bytes: Option<u64>,
    /// Extension hub URL.
    pub extension_hub_url: Option<String>,
    /// Extension hub username.
    pub extension_hub_username: Option<String>,
    /// Extension hub token; an empty string clears it.
    pub extension_hub_token: Option<String>,
}

/// General display and client settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the API view mirrors independent settings flags"
)]
pub struct GeneralSettingsResponse {
    /// `binary` or `decimal`.
    pub display_units: String,
    /// `normal` or `wide`.
    pub display_width: String,
    /// `side` or `top`.
    pub navigation_layout: String,
    /// The installation default language.
    pub default_language: String,
    /// Whether clients may add allocations.
    pub client_allocations_enabled: bool,
    /// Whether clients may manage databases.
    pub client_databases_enabled: bool,
    /// Whether clients may pick a random database host and generate a missing
    /// name.
    pub client_databases_allow_random: bool,
    /// Whether clients may create allocations.
    pub allocation_creation_enabled: bool,
    /// The client allocation port range.
    pub allocation_port_range: PortRangeResponse,
    /// Whether owners may edit server descriptions.
    pub editable_server_descriptions: bool,
    /// The file edit limit, in bytes.
    pub file_edit_limit_bytes: u64,
    /// The transfer batch timeout, in minutes.
    pub transfer_batch_timeout_minutes: u32,
}

/// A port range as the API renders it.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct PortRangeResponse {
    /// The first port.
    pub start: u16,
    /// The last port.
    pub end: u16,
}

/// Mail notification toggles.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the API view mirrors independent notification toggles"
)]
pub struct MailNotificationsResponse {
    /// Master toggle.
    pub enabled: bool,
    /// Account-created toggle.
    pub account_created: bool,
    /// Subuser-added toggle.
    pub subuser_added: bool,
    /// Subuser-removed toggle.
    pub subuser_removed: bool,
    /// Install-completed toggle.
    pub install_completed: bool,
    /// Reinstall-completed toggle.
    pub reinstall_completed: bool,
    /// Backup-completed toggle.
    pub backup_completed: bool,
    /// Restore-completed toggle.
    pub restore_completed: bool,
    /// Restore-failed toggle.
    pub restore_failed: bool,
}

/// Backup throttling settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupSettingsResponse {
    /// How many backups are allowed per period.
    pub backup_throttle_limit: u32,
    /// The throttle period, in minutes.
    pub backup_throttle_period_minutes: u32,
}

/// Miscellaneous display and captcha settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MiscellaneousSettingsResponse {
    /// The avatar provider.
    pub avatar_provider: String,
    /// Whether avatar uploads are enabled.
    pub avatar_uploads_enabled: bool,
    /// Whether captcha is enabled.
    pub captcha_enabled: bool,
    /// The captcha provider name.
    pub captcha_provider: String,
    /// Avatar providers an administrator may select.
    pub avatar_providers: Vec<String>,
    /// Captcha providers an administrator may select.
    pub captcha_providers: Vec<String>,
}

/// One action's rate limit.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct RateLimitResponse {
    /// How many requests are allowed in the period.
    pub limit: u32,
    /// The rolling window, in seconds.
    pub period_seconds: u64,
}

/// Activity, webhook, rate limit, and dashboard settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OperationsSettingsResponse {
    /// How many days activity records are kept.
    pub activity_retention_days: u32,
    /// Whether server feeds hide administrator actions.
    pub activity_hide_admin: bool,
    /// How many days webhook deliveries are kept.
    pub webhook_retention_days: u32,
    /// How long a webhook delivery may take, in seconds.
    pub webhook_timeout_seconds: u32,
    /// Per-action rate limits keyed by action name.
    pub rate_limits: BTreeMap<String, RateLimitResponse>,
    /// Whether the dashboard shows update controls.
    pub dashboard_update_entry: bool,
}

/// Extension host and hub settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionsSettingsResponse {
    /// Whether extensions load in safe mode.
    pub safe_mode: bool,
    /// Whether extension errors are surfaced in development mode.
    pub development_mode: bool,
    /// The largest import package, in bytes.
    pub import_size_limit_bytes: u64,
    /// The extension hub URL.
    pub hub_url: String,
    /// The extension hub username.
    pub hub_username: String,
    /// Whether a hub token is stored.
    pub hub_token_set: bool,
}

/// Which settings are read-only and why.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SettingsLocksResponse {
    /// Whether the configuration source is marked read-only.
    pub read_only: bool,
    /// Whether the panel runs in demo mode.
    pub demo_mode: bool,
    /// Setting keys locked by the process environment.
    pub locked_fields: Vec<String>,
}

/// Runtime panel settings grouped by area.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PanelSettingsResponse {
    /// General display and client settings.
    pub general: GeneralSettingsResponse,
    /// Mail notification toggles.
    pub mail: MailNotificationsResponse,
    /// Backup throttling.
    pub backup: BackupSettingsResponse,
    /// Avatar and captcha settings.
    pub miscellaneous: MiscellaneousSettingsResponse,
    /// Activity, webhook, rate limit, and dashboard settings.
    pub operations: OperationsSettingsResponse,
    /// Extension host and hub settings.
    pub extensions: ExtensionsSettingsResponse,
    /// Read-only flags.
    pub locks: SettingsLocksResponse,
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
        default_language: branding.default_language,
        light_enabled: branding.light_enabled,
        dark_enabled: branding.dark_enabled,
        forced_theme: branding.forced_theme.map(|mode| mode.as_str().to_owned()),
        attribution: AttributionView {
            text: branding.attribution.text,
            url: branding.attribution.url,
            visible: branding.attribution.visible,
        },
        display_width: branding.display_width.as_str().to_owned(),
        navigation_layout: branding.navigation_layout.as_str().to_owned(),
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

    let before = state.settings.branding().await.map_err(ApiError::from)?;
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
    let before_json = serde_json::to_value(&before).unwrap_or_default();
    let after_json = serde_json::to_value(&branding).unwrap_or_default();
    let _ = http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminSettingsUpdated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        domain_audit::field_changes(&before_json, &after_json),
        serde_json::json!({}),
    )
    .await;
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

/// `GET /settings`: the runtime settings grouped by area.
///
/// # Errors
///
/// Returns `403` without `settings view` or `settings list`.
#[utoipa::path(
    get,
    path = "/api/v1/settings",
    operation_id = "getPanelSettings",
    responses((status = 200, body = PanelSettingsResponse), (status = 403, description = "refused"))
)]
pub async fn get_panel_settings(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<PanelSettingsResponse>, ApiError> {
    require_read(&actor)?;
    let view = state
        .settings
        .panel_settings()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(panel_settings_response(&view)))
}

/// `PUT /settings`: change runtime panel settings.
///
/// # Errors
///
/// Returns `403` without `settings update`, in demo mode, for a read-only
/// configuration source, or for an environment-locked key; `422` for an
/// invalid value.
#[utoipa::path(
    put,
    path = "/api/v1/settings",
    operation_id = "updatePanelSettings",
    request_body = UpdatePanelSettings,
    responses(
        (status = 200, body = PanelSettingsResponse),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn update_panel_settings(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<UpdatePanelSettings>,
) -> Result<Json<PanelSettingsResponse>, ApiError> {
    actor.require(Permission::SettingsUpdate)?;
    let before = state
        .settings
        .refresh_panel_settings()
        .await
        .map_err(ApiError::from)?;
    let update = parse_panel_update(&state, request)?;
    let view = state
        .settings
        .set_panel_settings(update)
        .await
        .map_err(ApiError::from)?;
    let after = state.settings.current_panel_settings();
    state.apply_panel_settings(&after).map_err(ApiError::from)?;
    state
        .webhooks
        .set_retention(i64::from(after.webhook_retention_days()));
    state.webhooks.set_timeout(Duration::from_secs(u64::from(
        after.webhook_timeout_seconds(),
    )));
    state.webhooks.prune().await.map_err(ApiError::from)?;
    let cutoff = state.clock.now()
        - jiff::SignedDuration::from_hours(24 * i64::from(after.activity_retention_days()).max(1));
    state
        .audit
        .prune_activity(cutoff)
        .await
        .map_err(ApiError::from)?;
    let before_json = serde_json::to_value(&before).unwrap_or_default();
    let after_json = serde_json::to_value(&after).unwrap_or_default();
    let _ = http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminSettingsUpdated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        domain_audit::field_changes(&before_json, &after_json),
        serde_json::json!({}),
    )
    .await;
    Ok(Json(panel_settings_response(&view)))
}

fn parse_panel_update(
    state: &AppState,
    request: UpdatePanelSettings,
) -> Result<PanelSettingsUpdate, ApiError> {
    let display_units = match request.display_units.as_deref() {
        Some(text) => Some(text.parse::<DisplayUnits>().map_err(ApiError::from)?),
        None => None,
    };
    let display_width = match request.display_width.as_deref() {
        Some(text) => Some(text.parse::<DisplayWidth>().map_err(ApiError::from)?),
        None => None,
    };
    let navigation_layout = match request.navigation_layout.as_deref() {
        Some(text) => Some(text.parse::<NavigationLayout>().map_err(ApiError::from)?),
        None => None,
    };
    let default_language = request.default_language;
    let allocation_port_range = match request.allocation_port_range {
        Some(range) => Some(PortRange::new(range.start, range.end).map_err(ApiError::from)?),
        None => None,
    };
    let mail_notifications = request
        .mail_notifications
        .map(|mail| MailNotificationsUpdate {
            enabled: mail.enabled,
            account_created: mail.account_created,
            subuser_added: mail.subuser_added,
            subuser_removed: mail.subuser_removed,
            install_completed: mail.install_completed,
            reinstall_completed: mail.reinstall_completed,
            backup_completed: mail.backup_completed,
            restore_completed: mail.restore_completed,
            restore_failed: mail.restore_failed,
        });
    let rate_limits = match request.rate_limits {
        Some(limits) => {
            let mut parsed = BTreeMap::new();
            for (name, update) in limits {
                let action = name
                    .parse::<RateLimitActionSetting>()
                    .map_err(ApiError::from)?;
                let policy = RateLimitSetting::new(update.limit, update.period_seconds)
                    .map_err(ApiError::from)?;
                parsed.insert(action, policy);
            }
            Some(parsed)
        }
        None => None,
    };
    let extension_hub_token = match request.extension_hub_token {
        Some(text) if text.trim().is_empty() => Some(None),
        Some(text) => Some(Some(
            state.cipher.encrypt(text.trim()).map_err(ApiError::from)?,
        )),
        None => None,
    };
    Ok(PanelSettingsUpdate {
        display_units,
        display_width,
        navigation_layout,
        default_language,
        client_allocations_enabled: request.client_allocations_enabled,
        client_databases_enabled: request.client_databases_enabled,
        client_databases_allow_random: request.client_databases_allow_random,
        allocation_creation_enabled: request.allocation_creation_enabled,
        allocation_port_range,
        editable_server_descriptions: request.editable_server_descriptions,
        file_edit_limit_bytes: request.file_edit_limit_bytes,
        transfer_batch_timeout_minutes: request.transfer_batch_timeout_minutes,
        backup_throttle_limit: request.backup_throttle_limit,
        backup_throttle_period_minutes: request.backup_throttle_period_minutes,
        captcha_enabled: request.captcha_enabled,
        captcha_provider: request.captcha_provider,
        mail_notifications,
        activity_retention_days: request.activity_retention_days,
        activity_hide_admin: request.activity_hide_admin,
        webhook_retention_days: request.webhook_retention_days,
        webhook_timeout_seconds: request.webhook_timeout_seconds,
        rate_limits,
        dashboard_update_entry: request.dashboard_update_entry,
        extension_safe_mode: request.extension_safe_mode,
        extension_development_mode: request.extension_development_mode,
        extension_import_size_limit_bytes: request.extension_import_size_limit_bytes,
        extension_hub_url: request.extension_hub_url,
        extension_hub_username: request.extension_hub_username,
        extension_hub_token,
    })
}

fn panel_settings_response(view: &app_settings::PanelSettingsView) -> PanelSettingsResponse {
    PanelSettingsResponse {
        general: GeneralSettingsResponse {
            display_units: view.general.display_units.clone(),
            display_width: view.general.display_width.clone(),
            navigation_layout: view.general.navigation_layout.clone(),
            default_language: view.general.default_language.clone(),
            client_allocations_enabled: view.general.client_allocations_enabled,
            client_databases_enabled: view.general.client_databases_enabled,
            client_databases_allow_random: view.general.client_databases_allow_random,
            allocation_creation_enabled: view.general.allocation_creation_enabled,
            allocation_port_range: PortRangeResponse {
                start: view.general.allocation_port_range.start,
                end: view.general.allocation_port_range.end,
            },
            editable_server_descriptions: view.general.editable_server_descriptions,
            file_edit_limit_bytes: view.general.file_edit_limit_bytes,
            transfer_batch_timeout_minutes: view.general.transfer_batch_timeout_minutes,
        },
        mail: MailNotificationsResponse {
            enabled: view.mail.enabled,
            account_created: view.mail.account_created,
            subuser_added: view.mail.subuser_added,
            subuser_removed: view.mail.subuser_removed,
            install_completed: view.mail.install_completed,
            reinstall_completed: view.mail.reinstall_completed,
            backup_completed: view.mail.backup_completed,
            restore_completed: view.mail.restore_completed,
            restore_failed: view.mail.restore_failed,
        },
        backup: BackupSettingsResponse {
            backup_throttle_limit: view.backup.backup_throttle_limit,
            backup_throttle_period_minutes: view.backup.backup_throttle_period_minutes,
        },
        miscellaneous: MiscellaneousSettingsResponse {
            avatar_provider: view.miscellaneous.avatar_provider.clone(),
            avatar_uploads_enabled: view.miscellaneous.avatar_uploads_enabled,
            captcha_enabled: view.miscellaneous.captcha_enabled,
            captcha_provider: view.miscellaneous.captcha_provider.clone(),
            avatar_providers: view.miscellaneous.avatar_providers.clone(),
            captcha_providers: view.miscellaneous.captcha_providers.clone(),
        },
        operations: OperationsSettingsResponse {
            activity_retention_days: view.operations.activity_retention_days,
            activity_hide_admin: view.operations.activity_hide_admin,
            webhook_retention_days: view.operations.webhook_retention_days,
            webhook_timeout_seconds: view.operations.webhook_timeout_seconds,
            rate_limits: view
                .operations
                .rate_limits
                .iter()
                .map(|(action, policy)| {
                    (
                        action.clone(),
                        RateLimitResponse {
                            limit: policy.limit,
                            period_seconds: policy.period_seconds,
                        },
                    )
                })
                .collect(),
            dashboard_update_entry: view.operations.dashboard_update_entry,
        },
        extensions: ExtensionsSettingsResponse {
            safe_mode: view.extensions.safe_mode,
            development_mode: view.extensions.development_mode,
            import_size_limit_bytes: view.extensions.import_size_limit_bytes,
            hub_url: view.extensions.hub_url.clone(),
            hub_username: view.extensions.hub_username.clone(),
            hub_token_set: view.extensions.hub_token_set,
        },
        locks: SettingsLocksResponse {
            read_only: view.locks.read_only,
            demo_mode: view.locks.demo_mode,
            locked_fields: view.locks.locked_fields.clone(),
        },
    }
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
            "/api/v1/settings",
            route_get(get_panel_settings).put(update_panel_settings),
        )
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
        paths(
            public_branding,
            get_panel_settings,
            update_panel_settings,
            get_branding,
            update_branding,
            effective_theme
        ),
        components(schemas(
            BrandingUpdate,
            BrandingView,
            AttributionView,
            PublicBrandingView,
            ThemeView,
            UpdatePanelSettings,
            PanelSettingsResponse,
            GeneralSettingsResponse,
            PortRangeUpdate,
            PortRangeResponse,
            MailNotificationsUpdateDto,
            MailNotificationsResponse,
            BackupSettingsResponse,
            MiscellaneousSettingsResponse,
            OperationsSettingsResponse,
            RateLimitUpdate,
            RateLimitResponse,
            ExtensionsSettingsResponse,
            SettingsLocksResponse
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
