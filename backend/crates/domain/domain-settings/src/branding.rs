//! Installation branding and general settings.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::appearance::ThemeMode;

/// The default name of a fresh installation.
pub const DEFAULT_SITE_NAME: &str = "Alkalines Leaf";

/// The project's public repository, which the attribution footer links to.
pub const PROJECT_REPOSITORY_URL: &str = "https://github.com/alkalines/Leaf";

/// The attribution shown in the footer unless an administrator hides it.
pub const ATTRIBUTION_TEXT: &str = "Powered by Alkalines Leaf";

/// Whitelabel branding and identity settings for the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branding {
    site_name: String,
    logo: Option<String>,
    favicon: Option<String>,
    primary_color: String,
    accent_color: String,
    default_theme: ThemeMode,
    light_enabled: bool,
    dark_enabled: bool,
    forced_theme: Option<ThemeMode>,
    attribution_visible: bool,
    avatar_provider: crate::avatar::AvatarProviderSetting,
}

impl Default for Branding {
    fn default() -> Self {
        Self {
            site_name: DEFAULT_SITE_NAME.to_owned(),
            logo: None,
            favicon: None,
            primary_color: "#0f172a".to_owned(),
            accent_color: "#2563eb".to_owned(),
            default_theme: ThemeMode::System,
            light_enabled: true,
            dark_enabled: true,
            forced_theme: None,
            attribution_visible: true,
            avatar_provider: crate::avatar::AvatarProviderSetting::Initials,
        }
    }
}

impl Branding {
    /// Validate and build a full set of branding settings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, a malformed color,
    /// or a disabled default theme.
    #[expect(
        clippy::too_many_arguments,
        reason = "the settings record carries every branding field; a builder would only rename them"
    )]
    pub fn new(
        site_name: impl Into<String>,
        logo: Option<String>,
        favicon: Option<String>,
        primary_color: impl Into<String>,
        accent_color: impl Into<String>,
        default_theme: ThemeMode,
        light_enabled: bool,
        dark_enabled: bool,
        forced_theme: Option<ThemeMode>,
        attribution_visible: bool,
        avatar_provider: crate::avatar::AvatarProviderSetting,
    ) -> Result<Self, DomainError> {
        let site_name = site_name.into();
        if site_name.trim().is_empty() {
            return Err(DomainError::validation("site_name", "blank"));
        }

        let primary_color = primary_color.into();
        validate_color("primary_color", &primary_color)?;
        let accent_color = accent_color.into();
        validate_color("accent_color", &accent_color)?;

        if !light_enabled && !dark_enabled {
            return Err(DomainError::validation(
                "light_enabled",
                "at least one mode must stay enabled",
            ));
        }

        if default_theme == ThemeMode::Light && !light_enabled {
            return Err(DomainError::validation(
                "default_theme",
                "the default mode is disabled",
            ));
        }

        if default_theme == ThemeMode::Dark && !dark_enabled {
            return Err(DomainError::validation(
                "default_theme",
                "the default mode is disabled",
            ));
        }

        Ok(Self {
            site_name,
            logo,
            favicon,
            primary_color,
            accent_color,
            default_theme,
            light_enabled,
            dark_enabled,
            forced_theme,
            attribution_visible,
            avatar_provider,
        })
    }

    /// The site name.
    #[must_use]
    pub fn site_name(&self) -> &str {
        &self.site_name
    }

    /// The logo asset URL, when set.
    #[must_use]
    pub fn logo(&self) -> Option<&str> {
        self.logo.as_deref()
    }

    /// The favicon asset URL, when set.
    #[must_use]
    pub fn favicon(&self) -> Option<&str> {
        self.favicon.as_deref()
    }

    /// The primary color.
    #[must_use]
    pub fn primary_color(&self) -> &str {
        &self.primary_color
    }

    /// The accent color.
    #[must_use]
    pub fn accent_color(&self) -> &str {
        &self.accent_color
    }

    /// The installation default theme.
    #[must_use]
    pub fn default_theme(&self) -> ThemeMode {
        self.default_theme
    }

    /// Whether the light palette is available.
    #[must_use]
    pub fn light_enabled(&self) -> bool {
        self.light_enabled
    }

    /// Whether the dark palette is available.
    #[must_use]
    pub fn dark_enabled(&self) -> bool {
        self.dark_enabled
    }

    /// The forced theme, when an administrator pinned one.
    #[must_use]
    pub fn forced_theme(&self) -> Option<ThemeMode> {
        self.forced_theme
    }

    /// Whether the attribution footer is shown.
    #[must_use]
    pub fn attribution_visible(&self) -> bool {
        self.attribution_visible
    }

    /// The configured avatar provider.
    #[must_use]
    pub fn avatar_provider(&self) -> crate::avatar::AvatarProviderSetting {
        self.avatar_provider.clone()
    }

    /// Change the site name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name.
    pub fn set_site_name(&mut self, name: impl Into<String>) -> Result<(), DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("site_name", "blank"));
        }
        self.site_name = name;
        Ok(())
    }

    /// Set or clear the logo.
    pub fn set_logo(&mut self, logo: Option<String>) {
        self.logo = logo;
    }

    /// Set or clear the favicon.
    pub fn set_favicon(&mut self, favicon: Option<String>) {
        self.favicon = favicon;
    }

    /// Set the primary color.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed color.
    pub fn set_primary_color(&mut self, color: impl Into<String>) -> Result<(), DomainError> {
        let color = color.into();
        validate_color("primary_color", &color)?;
        self.primary_color = color;
        Ok(())
    }

    /// Set the accent color.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed color.
    pub fn set_accent_color(&mut self, color: impl Into<String>) -> Result<(), DomainError> {
        let color = color.into();
        validate_color("accent_color", &color)?;
        self.accent_color = color;
        Ok(())
    }

    /// Set the default theme.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the chosen mode is disabled.
    pub fn set_default_theme(&mut self, theme: ThemeMode) -> Result<(), DomainError> {
        if (theme == ThemeMode::Light && !self.light_enabled)
            || (theme == ThemeMode::Dark && !self.dark_enabled)
        {
            return Err(DomainError::validation(
                "default_theme",
                "the default mode is disabled",
            ));
        }
        self.default_theme = theme;
        Ok(())
    }

    /// Enable or disable light mode.
    pub fn set_light_enabled(&mut self, enabled: bool) {
        self.light_enabled = enabled;
    }

    /// Enable or disable dark mode.
    pub fn set_dark_enabled(&mut self, enabled: bool) {
        self.dark_enabled = enabled;
    }

    /// Force a mode, or clear the force.
    pub fn set_forced_theme(&mut self, theme: Option<ThemeMode>) {
        self.forced_theme = theme;
    }

    /// Show or hide the attribution footer.
    pub fn set_attribution_visible(&mut self, visible: bool) {
        self.attribution_visible = visible;
    }

    /// Set the avatar provider.
    pub fn set_avatar_provider(&mut self, provider: crate::avatar::AvatarProviderSetting) {
        self.avatar_provider = provider;
    }

    /// The attribution metadata, always reported even when hidden.
    #[must_use]
    pub fn attribution() -> Attribution {
        Attribution {
            text: ATTRIBUTION_TEXT.to_owned(),
            url: PROJECT_REPOSITORY_URL.to_owned(),
        }
    }
}

/// The footer attribution, reported regardless of its visibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribution {
    /// The text to show.
    pub text: String,
    /// The repository the text links to.
    pub url: String,
}

/// Validate a `#rrggbb` color.
fn validate_color(field: &'static str, color: &str) -> Result<(), DomainError> {
    let Some(hex) = color.strip_prefix('#') else {
        return Err(DomainError::validation(field, "expected #rrggbb"));
    };

    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DomainError::validation(field, "expected #rrggbb"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_color_is_rejected() {
        let mut branding = Branding::default();
        assert!(branding.set_primary_color("blue").is_err());
        assert!(branding.set_accent_color("#12345").is_err());
    }

    #[test]
    fn a_disabled_default_theme_is_rejected() {
        let error = Branding::new(
            "Leaf",
            None,
            None,
            "#000000",
            "#ffffff",
            ThemeMode::Dark,
            true,
            false,
            None,
            true,
            crate::avatar::AvatarProviderSetting::Initials,
        )
        .expect_err("dark is disabled");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn the_attribution_metadata_is_always_available() {
        let attribution = Branding::attribution();
        assert_eq!(attribution.text, ATTRIBUTION_TEXT);
        assert!(attribution.url.contains("github.com"));
    }
}
