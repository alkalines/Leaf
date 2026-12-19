//! Runtime panel settings: locked reads, validated writes, and views grouped
//! by area.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use domain_settings::{
    AvatarProviderSetting, MailNotifications, PanelSettings, PanelSettingsUpdate, PortRange,
    RateLimitActionSetting,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::environment::SettingsEnvironment;
use crate::service::SettingsService;

/// A port range as the settings screen renders it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortRangeView {
    /// The first port.
    pub start: u16,
    /// The last port.
    pub end: u16,
}

/// One action's rate limit as the settings screen renders it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitView {
    /// How many requests are allowed in the period.
    pub limit: u32,
    /// The rolling window, in seconds.
    pub period_seconds: u64,
}

/// General display and client behavior settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the view mirrors independent settings flags"
)]
pub struct GeneralSettingsView {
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
    /// Whether clients may create new allocations.
    pub allocation_creation_enabled: bool,
    /// The port range clients may allocate from.
    pub allocation_port_range: PortRangeView,
    /// Whether owners may edit server descriptions.
    pub editable_server_descriptions: bool,
    /// The file edit limit, in bytes.
    pub file_edit_limit_bytes: u64,
    /// The transfer batch timeout, in minutes.
    pub transfer_batch_timeout_minutes: u32,
}

/// Installation mail notification toggles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the view mirrors independent notification toggles"
)]
pub struct MailNotificationsView {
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSettingsView {
    /// How many backups are allowed per period; zero disables the throttle.
    pub backup_throttle_limit: u32,
    /// The throttle period, in minutes.
    pub backup_throttle_period_minutes: u32,
}

/// Miscellaneous display and captcha settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MiscellaneousSettingsView {
    /// The avatar provider.
    pub avatar_provider: String,
    /// Whether avatar uploads are enabled.
    pub avatar_uploads_enabled: bool,
    /// Captcha is enabled.
    pub captcha_enabled: bool,
    /// The captcha provider name.
    pub captcha_provider: String,
    /// Avatar providers an administrator may select: built-ins first, then
    /// providers registered by enabled extensions.
    pub avatar_providers: Vec<String>,
    /// Captcha providers an administrator may select: `none` first, then
    /// providers registered by enabled extensions.
    pub captcha_providers: Vec<String>,
}

/// Activity, webhook, rate limit, and dashboard operations settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationsSettingsView {
    /// How many days activity records are kept.
    pub activity_retention_days: u32,
    /// Whether server feeds hide administrator actions.
    pub activity_hide_admin: bool,
    /// How many days webhook deliveries are kept.
    pub webhook_retention_days: u32,
    /// How long a webhook delivery may take, in seconds.
    pub webhook_timeout_seconds: u32,
    /// Per-action rate limits keyed by action name.
    pub rate_limits: BTreeMap<String, RateLimitView>,
    /// Whether the dashboard shows update controls.
    pub dashboard_update_entry: bool,
}

/// Extension host and hub settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionsSettingsView {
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
    /// Whether a hub token is stored; the token itself is never returned.
    pub hub_token_set: bool,
}

/// Which settings are read-only and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsLocksView {
    /// Whether the configuration source is marked read-only.
    pub read_only: bool,
    /// Whether the panel runs in demo mode.
    pub demo_mode: bool,
    /// Setting keys locked by the process environment.
    pub locked_fields: Vec<String>,
}

/// The full runtime panel settings, grouped by area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelSettingsView {
    /// General display and client settings.
    pub general: GeneralSettingsView,
    /// Mail notification toggles.
    pub mail: MailNotificationsView,
    /// Backup throttling.
    pub backup: BackupSettingsView,
    /// Avatar and captcha settings.
    pub miscellaneous: MiscellaneousSettingsView,
    /// Activity, webhook, rate limit, and dashboard settings.
    pub operations: OperationsSettingsView,
    /// Extension host and hub settings.
    pub extensions: ExtensionsSettingsView,
    /// Read-only flags.
    pub locks: SettingsLocksView,
}

impl PanelSettingsView {
    /// Build the view from effective settings.
    #[must_use]
    pub fn from_settings(
        settings: &PanelSettings,
        avatar_provider: &AvatarProviderSetting,
        environment: &SettingsEnvironment,
        captcha_providers: &[String],
        avatar_providers: &[String],
    ) -> Self {
        let mail: &MailNotifications = settings.mail_notifications();
        let range: PortRange = settings.allocation_port_range();
        let rate_limits = RateLimitActionSetting::ALL
            .iter()
            .map(|action| {
                let policy = settings.rate_limit(*action);
                (
                    action.as_str().to_owned(),
                    RateLimitView {
                        limit: policy.limit(),
                        period_seconds: policy.period_seconds(),
                    },
                )
            })
            .collect();
        Self {
            general: GeneralSettingsView {
                display_units: settings.display_units().as_str().to_owned(),
                default_language: settings.default_language().to_owned(),
                display_width: settings.display_width().as_str().to_owned(),
                navigation_layout: settings.navigation_layout().as_str().to_owned(),
                client_allocations_enabled: settings.client_allocations_enabled(),
                client_databases_enabled: settings.client_databases_enabled(),
                client_databases_allow_random: settings.client_databases_allow_random(),
                allocation_creation_enabled: settings.allocation_creation_enabled(),
                allocation_port_range: PortRangeView {
                    start: range.start(),
                    end: range.end(),
                },
                editable_server_descriptions: settings.editable_server_descriptions(),
                file_edit_limit_bytes: settings.file_edit_limit_bytes(),
                transfer_batch_timeout_minutes: settings.transfer_batch_timeout_minutes(),
            },
            mail: MailNotificationsView {
                enabled: mail.enabled(),
                account_created: mail.account_created(),
                subuser_added: mail.subuser_added(),
                subuser_removed: mail.subuser_removed(),
                install_completed: mail.install_completed(),
                reinstall_completed: mail.reinstall_completed(),
                backup_completed: mail.backup_completed(),
                restore_completed: mail.restore_completed(),
                restore_failed: mail.restore_failed(),
            },
            backup: BackupSettingsView {
                backup_throttle_limit: settings.backup_throttle_limit(),
                backup_throttle_period_minutes: settings.backup_throttle_period_minutes(),
            },
            miscellaneous: MiscellaneousSettingsView {
                avatar_provider: avatar_provider.as_str().to_owned(),
                avatar_uploads_enabled: avatar_provider.allows_uploads(),
                captcha_enabled: settings.captcha_enabled(),
                captcha_provider: settings.captcha_provider().to_owned(),
                avatar_providers: avatar_providers.to_vec(),
                captcha_providers: captcha_providers.to_vec(),
            },
            operations: OperationsSettingsView {
                activity_retention_days: settings.activity_retention_days(),
                activity_hide_admin: settings.activity_hide_admin(),
                webhook_retention_days: settings.webhook_retention_days(),
                webhook_timeout_seconds: settings.webhook_timeout_seconds(),
                rate_limits,
                dashboard_update_entry: settings.dashboard_update_entry(),
            },
            extensions: ExtensionsSettingsView {
                safe_mode: settings.extension_safe_mode(),
                development_mode: settings.extension_development_mode(),
                import_size_limit_bytes: settings.extension_import_size_limit_bytes(),
                hub_url: settings.extension_hub_url().to_owned(),
                hub_username: settings.extension_hub_username().to_owned(),
                hub_token_set: settings.has_extension_hub_token(),
            },
            locks: SettingsLocksView {
                read_only: environment.read_only(),
                demo_mode: environment.demo_mode(),
                locked_fields: environment.overrides().keys().cloned().collect(),
            },
        }
    }
}

impl SettingsService {
    /// Reload the runtime snapshot from storage plus environment overrides.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a stored or environment value
    /// is invalid, and propagates storage failures.
    pub async fn refresh_panel_settings(&self) -> Result<PanelSettings, DomainError> {
        let stored = self.repository.load_panel_settings().await?;
        let environment = self.environment();
        let mut effective = stored;
        environment.apply_to(&mut effective)?;
        self.ensure_supported_language(&effective)?;
        *self.runtime.write().unwrap_or_else(PoisonError::into_inner) = effective.clone();
        Ok(effective)
    }

    /// Read the current runtime settings with lock flags and grouped values.
    ///
    /// # Errors
    ///
    /// Propagates storage and validation failures.
    pub async fn panel_settings(&self) -> Result<PanelSettingsView, DomainError> {
        let effective = self.refresh_panel_settings().await?;
        let branding = self.repository.load_branding().await?;
        Ok(PanelSettingsView::from_settings(
            &effective,
            &branding.avatar_provider(),
            &self.environment(),
            &self.captcha_provider_names(),
            &self.avatar_provider_names(),
        ))
    }

    /// Validate and save a partial runtime settings update.
    ///
    /// Demo mode, a read-only configuration source, and any environment-locked
    /// key refuse the change before anything is stored.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the panel is read-only or a
    /// touched setting is locked, [`DomainError::Validation`] for an invalid
    /// value, and propagates storage failures.
    pub async fn set_panel_settings(
        &self,
        update: PanelSettingsUpdate,
    ) -> Result<PanelSettingsView, DomainError> {
        let environment = self.environment();
        if environment.demo_mode() || environment.read_only() {
            return Err(DomainError::Forbidden);
        }
        for key in update.touched_keys() {
            if environment.is_locked(key) {
                return Err(DomainError::Forbidden);
            }
        }
        let stored = self.repository.load_panel_settings().await?;
        let candidate = stored.apply(&update)?;
        let mut effective = candidate.clone();
        environment.apply_to(&mut effective)?;
        effective.validate()?;
        self.ensure_supported_language(&effective)?;
        self.repository.save_panel_settings(&candidate).await?;
        *self.runtime.write().unwrap_or_else(PoisonError::into_inner) = effective.clone();
        let branding = self.repository.load_branding().await?;
        Ok(PanelSettingsView::from_settings(
            &effective,
            &branding.avatar_provider(),
            &environment,
            &self.captcha_provider_names(),
            &self.avatar_provider_names(),
        ))
    }

    /// Whether `key` is currently locked against changes.
    #[must_use]
    pub fn is_locked(&self, key: &str) -> bool {
        let environment = self.environment();
        environment.demo_mode() || environment.read_only() || environment.is_locked(key)
    }

    /// Refuse a default language without a core catalog or a plugin language
    /// pack.
    fn ensure_supported_language(&self, settings: &PanelSettings) -> Result<(), DomainError> {
        let language = settings.default_language();
        let plugin_pack = self.extension_points.as_ref().is_some_and(|registry| {
            registry
                .language_packs()
                .iter()
                .any(|pack| pack.locale == language)
        });
        if leaf_kernel::language::is_supported_language(language) || plugin_pack {
            Ok(())
        } else {
            Err(DomainError::validation(
                "default_language",
                format!("no catalog for `{language}`"),
            ))
        }
    }
}
