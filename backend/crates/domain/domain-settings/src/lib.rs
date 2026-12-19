//! Settings: installation branding, themes, and identity configuration.

pub mod appearance;
pub mod avatar;
pub mod branding;
pub mod panel;
pub mod repository;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use appearance::{ThemeMode, resolve_theme};
pub use avatar::AvatarProviderSetting;
pub use branding::{
    ATTRIBUTION_TEXT, Attribution, Branding, DEFAULT_SITE_NAME, PROJECT_REPOSITORY_URL,
};
pub use panel::{
    DEFAULT_ACTIVITY_RETENTION_DAYS, DEFAULT_ALLOCATION_PORT_END, DEFAULT_ALLOCATION_PORT_START,
    DEFAULT_BACKUP_THROTTLE_PERIOD_MINUTES, DEFAULT_EXTENSION_IMPORT_SIZE_LIMIT_BYTES,
    DEFAULT_FILE_EDIT_LIMIT_BYTES, DEFAULT_TRANSFER_BATCH_TIMEOUT_MINUTES,
    DEFAULT_WEBHOOK_RETENTION_DAYS, DEFAULT_WEBHOOK_TIMEOUT_SECONDS, DisplayUnits, DisplayWidth,
    MailNotification, MailNotifications, MailNotificationsUpdate, NavigationLayout,
    PANEL_SETTING_KEYS, PanelSettings, PanelSettingsUpdate, PortRange, RateLimitActionSetting,
    RateLimitSetting,
};
pub use repository::SettingsRepository;
