//! The settings service: branding reads and writes, the public subset,
//! the avatar provider gate, theme resolution, and runtime panel settings
//! over stored settings.

use std::sync::{Arc, PoisonError, RwLock};

use domain_extensions::ExtensionPointRegistry;
use domain_settings::{
    AvatarProviderSetting, Branding, DisplayWidth, NavigationLayout, PanelSettings,
    SettingsRepository, ThemeMode,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::appearance::resolve_appearance;
use crate::assets::{AssetValidator, ImageAssetValidator};
use crate::environment::SettingsEnvironment;

/// A partial branding update; outer None leaves a field unchanged,
/// inner None clears a nullable field (logo, favicon, forced theme).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BrandingChanges {
    /// New site name.
    pub site_name: Option<String>,
    /// New logo reference, or Some(None) to clear it.
    pub logo: Option<Option<String>>,
    /// New favicon reference, or Some(None) to clear it.
    pub favicon: Option<Option<String>>,
    /// New primary color (#rrggbb).
    pub primary_color: Option<String>,
    /// New accent color (#rrggbb).
    pub accent_color: Option<String>,
    /// New installation default theme.
    pub default_theme: Option<ThemeMode>,
    /// Whether light mode is offered.
    pub light_enabled: Option<bool>,
    /// Whether dark mode is offered.
    pub dark_enabled: Option<bool>,
    /// Forced theme, or Some(None) to stop forcing.
    pub forced_theme: Option<Option<ThemeMode>>,
    /// Whether the attribution footer is shown.
    pub attribution_visible: Option<bool>,
    /// Avatar provider.
    pub avatar_provider: Option<AvatarProviderSetting>,
}

/// The full branding settings, as shown on the admin settings screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrandingView {
    /// Site name.
    pub site_name: String,
    /// Logo reference, when set.
    pub logo: Option<String>,
    /// Favicon reference, when set.
    pub favicon: Option<String>,
    /// Primary color (#rrggbb).
    pub primary_color: String,
    /// Accent color (#rrggbb).
    pub accent_color: String,
    /// Installation default theme.
    pub default_theme: ThemeMode,
    /// Whether light mode is offered.
    pub light_enabled: bool,
    /// Whether dark mode is offered.
    pub dark_enabled: bool,
    /// Forced theme, when pinned by an administrator.
    pub forced_theme: Option<ThemeMode>,
    /// Whether the attribution footer is shown.
    pub attribution_visible: bool,
    /// Avatar provider.
    pub avatar_provider: AvatarProviderSetting,
}

/// The footer attribution, always carrying text and URL even when hidden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributionView {
    /// Attribution text.
    pub text: String,
    /// Repository the text links to.
    pub url: String,
    /// Whether the footer should render it.
    pub visible: bool,
}

/// The unauthenticated branding subset rendered before sign-in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicBranding {
    /// Site name.
    pub site_name: String,
    /// Logo reference, when set.
    pub logo: Option<String>,
    /// Favicon reference, when set.
    pub favicon: Option<String>,
    /// Primary color (#rrggbb).
    pub primary_color: String,
    /// Accent color (#rrggbb).
    pub accent_color: String,
    /// Installation default theme.
    pub default_theme: ThemeMode,
    /// The installation default language.
    pub default_language: String,
    /// Whether light mode is offered.
    pub light_enabled: bool,
    /// Whether dark mode is offered.
    pub dark_enabled: bool,
    /// Forced theme, when pinned by an administrator.
    pub forced_theme: Option<ThemeMode>,
    /// Attribution metadata; text and URL are present even when hidden.
    pub attribution: AttributionView,
    /// How wide the panel layout is rendered.
    pub display_width: DisplayWidth,
    /// Where the primary navigation is placed.
    pub navigation_layout: NavigationLayout,
}

/// Branding settings service over the settings repository.
///
/// Authorization is the caller's job: the HTTP layer gates writes behind an
/// administrator extractor. This service validates and persists, and it
/// validates before saving, so a rejected change keeps the previous value.
pub struct SettingsService {
    pub(crate) repository: Arc<dyn SettingsRepository>,
    pub(crate) validator: Arc<dyn AssetValidator>,
    pub(crate) environment: RwLock<SettingsEnvironment>,
    pub(crate) runtime: RwLock<PanelSettings>,
    pub(crate) extension_points: Option<Arc<ExtensionPointRegistry>>,
}

impl SettingsService {
    /// Build the service with the default image asset validator.
    #[must_use]
    pub fn new(repository: Arc<dyn SettingsRepository>) -> Self {
        Self::with_environment(repository, SettingsEnvironment::default())
    }

    /// Build the service with an explicit configuration environment.
    #[must_use]
    pub fn with_environment(
        repository: Arc<dyn SettingsRepository>,
        environment: SettingsEnvironment,
    ) -> Self {
        Self::with_asset_validator_and_environment(
            repository,
            Arc::new(ImageAssetValidator),
            environment,
        )
    }

    /// Build the service with a custom asset validator.
    #[must_use]
    pub fn with_asset_validator(
        repository: Arc<dyn SettingsRepository>,
        validator: Arc<dyn AssetValidator>,
    ) -> Self {
        Self::with_asset_validator_and_environment(
            repository,
            validator,
            SettingsEnvironment::default(),
        )
    }

    /// Build the service with a custom asset validator and environment.
    #[must_use]
    pub fn with_asset_validator_and_environment(
        repository: Arc<dyn SettingsRepository>,
        validator: Arc<dyn AssetValidator>,
        environment: SettingsEnvironment,
    ) -> Self {
        Self {
            repository,
            validator,
            environment: RwLock::new(environment),
            runtime: RwLock::new(PanelSettings::default()),
            extension_points: None,
        }
    }

    /// Include providers registered by enabled extensions in the settings
    /// catalogs.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extension_points = Some(registry);
        self
    }

    /// Avatar provider names available for selection.
    pub(super) fn avatar_provider_names(&self) -> Vec<String> {
        let mut names = ["initials", "gravatar", "uploads"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if let Some(registry) = &self.extension_points {
            for provider in registry.avatar_providers() {
                if !names.contains(&provider.name) {
                    names.push(provider.name);
                }
            }
        }
        names
    }

    /// Captcha provider names available for selection.
    pub(super) fn captcha_provider_names(&self) -> Vec<String> {
        let mut names = vec!["none".to_owned()];
        if let Some(registry) = &self.extension_points {
            for provider in registry.captcha_providers() {
                if !names.contains(&provider.name) {
                    names.push(provider.name);
                }
            }
        }
        names
    }

    /// The current configuration environment.
    #[must_use]
    pub fn environment(&self) -> SettingsEnvironment {
        self.environment
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replace the configuration environment.
    pub fn set_environment(&self, environment: SettingsEnvironment) {
        *self
            .environment
            .write()
            .unwrap_or_else(PoisonError::into_inner) = environment;
    }

    /// Whether the panel runs in demo mode.
    #[must_use]
    pub fn demo_mode(&self) -> bool {
        self.environment
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .demo_mode()
    }

    /// Whether the configuration source is marked read-only.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.environment
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .read_only()
    }

    /// The runtime panel settings snapshot for request and background work.
    #[must_use]
    pub fn current_panel_settings(&self) -> PanelSettings {
        self.runtime
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The current mail notification toggles.
    #[must_use]
    pub fn mail_notifications(&self) -> domain_settings::MailNotifications {
        self.current_panel_settings().mail_notifications().clone()
    }

    /// Load the current branding settings.
    ///
    /// # Errors
    ///
    /// Propagates a repository failure.
    pub async fn branding(&self) -> Result<BrandingView, DomainError> {
        let branding = self.repository.load_branding().await?;
        Ok(BrandingView::from(&branding))
    }

    /// Load the unauthenticated branding subset for the sign-in view.
    ///
    /// # Errors
    ///
    /// Propagates a repository failure.
    pub async fn public_branding(&self) -> Result<PublicBranding, DomainError> {
        let branding = self.repository.load_branding().await?;
        let settings = self.refresh_panel_settings().await?;
        Ok(PublicBranding::from(&branding)
            .with_default_language(settings.default_language())
            .with_display_width(settings.display_width())
            .with_navigation_layout(settings.navigation_layout()))
    }

    /// Apply branding changes atomically: every field is validated and the
    /// merged settings are rebuilt through the domain invariants before
    /// anything is saved, so a rejection keeps the previous settings.
    ///
    /// # Errors
    ///
    /// Returns a validation error for a blank site name, a malformed color,
    /// an unsupported or oversized logo/favicon, both modes disabled, or a
    /// disabled default theme. Propagates repository failures.
    pub async fn set_branding(
        &self,
        changes: BrandingChanges,
    ) -> Result<BrandingView, DomainError> {
        let current = self.repository.load_branding().await?;

        if let Some(Some(logo)) = &changes.logo {
            self.validator.validate("logo", logo).await?;
        }
        if let Some(Some(favicon)) = &changes.favicon {
            self.validator.validate("favicon", favicon).await?;
        }

        let candidate = Branding::new(
            changes
                .site_name
                .unwrap_or_else(|| current.site_name().to_owned()),
            changes
                .logo
                .unwrap_or_else(|| current.logo().map(ToOwned::to_owned)),
            changes
                .favicon
                .unwrap_or_else(|| current.favicon().map(ToOwned::to_owned)),
            changes
                .primary_color
                .unwrap_or_else(|| current.primary_color().to_owned()),
            changes
                .accent_color
                .unwrap_or_else(|| current.accent_color().to_owned()),
            changes.default_theme.unwrap_or(current.default_theme()),
            changes.light_enabled.unwrap_or(current.light_enabled()),
            changes.dark_enabled.unwrap_or(current.dark_enabled()),
            changes.forced_theme.unwrap_or(current.forced_theme()),
            changes
                .attribution_visible
                .unwrap_or(current.attribution_visible()),
            changes.avatar_provider.unwrap_or(current.avatar_provider()),
        )?;

        self.repository.save_branding(&candidate).await?;
        Ok(BrandingView::from(&candidate))
    }

    /// The configured avatar provider.
    ///
    /// # Errors
    ///
    /// Propagates a repository failure.
    pub async fn avatar_provider(&self) -> Result<AvatarProviderSetting, DomainError> {
        Ok(self.repository.load_branding().await?.avatar_provider())
    }

    /// Refuse avatar uploads unless the provider is uploads.
    ///
    /// # Errors
    ///
    /// Returns a validation error when uploads are not enabled.
    /// Propagates repository failures.
    pub async fn assert_uploads_allowed(&self) -> Result<(), DomainError> {
        if self.avatar_provider().await?.allows_uploads() {
            Ok(())
        } else {
            Err(DomainError::validation(
                "avatar_provider",
                "uploads are not enabled",
            ))
        }
    }

    /// Validate an avatar reference before storing it, using the same image
    /// rules as the branding assets.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an unsupported type or an oversized
    /// image.
    pub async fn validate_avatar(&self, value: &str) -> Result<(), DomainError> {
        self.validator.validate("avatar", value).await
    }

    /// The footer attribution metadata, always with text and URL; only the
    /// visibility flag follows the setting, so the footer hides it while
    /// panel metadata still reports it.
    ///
    /// # Errors
    ///
    /// Propagates a repository failure.
    pub async fn attribution(&self) -> Result<AttributionView, DomainError> {
        let branding = self.repository.load_branding().await?;
        Ok(attribution_view(&branding))
    }

    /// Resolve the effective theme for a stored preference (or none, for a
    /// signed-out visitor with no device-local choice), against the
    /// current installation settings.
    ///
    /// # Errors
    ///
    /// Propagates a repository failure.
    pub async fn effective_theme(
        &self,
        user_preference: Option<ThemeMode>,
    ) -> Result<ThemeMode, DomainError> {
        let branding = self.repository.load_branding().await?;
        Ok(resolve_appearance(user_preference, &branding))
    }
}

/// Build the attribution view from the stored visibility.
fn attribution_view(branding: &Branding) -> AttributionView {
    let attribution = Branding::attribution();
    AttributionView {
        text: attribution.text,
        url: attribution.url,
        visible: branding.attribution_visible(),
    }
}

impl From<&Branding> for BrandingView {
    fn from(branding: &Branding) -> Self {
        Self {
            site_name: branding.site_name().to_owned(),
            logo: branding.logo().map(ToOwned::to_owned),
            favicon: branding.favicon().map(ToOwned::to_owned),
            primary_color: branding.primary_color().to_owned(),
            accent_color: branding.accent_color().to_owned(),
            default_theme: branding.default_theme(),
            light_enabled: branding.light_enabled(),
            dark_enabled: branding.dark_enabled(),
            forced_theme: branding.forced_theme(),
            attribution_visible: branding.attribution_visible(),
            avatar_provider: branding.avatar_provider(),
        }
    }
}

impl From<&Branding> for PublicBranding {
    fn from(branding: &Branding) -> Self {
        Self {
            site_name: branding.site_name().to_owned(),
            logo: branding.logo().map(ToOwned::to_owned),
            favicon: branding.favicon().map(ToOwned::to_owned),
            primary_color: branding.primary_color().to_owned(),
            accent_color: branding.accent_color().to_owned(),
            default_theme: branding.default_theme(),
            default_language: leaf_kernel::language::DEFAULT_LANGUAGE.to_owned(),
            light_enabled: branding.light_enabled(),
            dark_enabled: branding.dark_enabled(),
            forced_theme: branding.forced_theme(),
            display_width: DisplayWidth::Normal,
            navigation_layout: NavigationLayout::Side,
            attribution: attribution_view(branding),
        }
    }
}

impl PublicBranding {
    /// Set the installation default language.
    #[must_use]
    pub fn with_default_language(mut self, language: &str) -> Self {
        language.clone_into(&mut self.default_language);
        self
    }

    /// Set the panel display width.
    #[must_use]
    pub fn with_display_width(mut self, width: DisplayWidth) -> Self {
        self.display_width = width;
        self
    }

    /// Set the primary navigation layout.
    #[must_use]
    pub fn with_navigation_layout(mut self, layout: NavigationLayout) -> Self {
        self.navigation_layout = layout;
        self
    }
}
