//! `SettingsService`: installation branding settings and theme resolution.

pub mod appearance;
pub mod assets;
pub mod service;

pub use appearance::{effective_theme, resolve_appearance};
pub use assets::{AssetValidator, ImageAssetValidator, MAX_ASSET_BYTES};
pub use service::{
    AttributionView, BrandingChanges, BrandingView, PublicBranding, SettingsService,
};
