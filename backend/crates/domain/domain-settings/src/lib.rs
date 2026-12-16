//! Settings: installation branding, themes, and identity configuration.

pub mod appearance;
pub mod avatar;
pub mod branding;
pub mod repository;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use appearance::{ThemeMode, resolve_theme};
pub use avatar::AvatarProviderSetting;
pub use branding::{
    ATTRIBUTION_TEXT, Attribution, Branding, DEFAULT_SITE_NAME, PROJECT_REPOSITORY_URL,
};
pub use repository::SettingsRepository;
