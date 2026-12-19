//! `SettingsService`: installation branding settings, runtime panel
//! settings, environment locks, and theme resolution.

pub mod appearance;
pub mod assets;
pub mod environment;
pub mod panel;
pub mod service;

pub use appearance::{effective_theme, resolve_appearance};
pub use assets::{AssetValidator, ImageAssetValidator, MAX_ASSET_BYTES};
pub use environment::{MAIL_SETTING_KEYS, SettingsEnvironment, env_name};
pub use panel::{
    BackupSettingsView, ExtensionsSettingsView, GeneralSettingsView, MailNotificationsView,
    MiscellaneousSettingsView, OperationsSettingsView, PanelSettingsView, PortRangeView,
    RateLimitView, SettingsLocksView,
};
pub use service::{
    AttributionView, BrandingChanges, BrandingView, PublicBranding, SettingsService,
};
