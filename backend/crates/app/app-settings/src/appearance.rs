//! Appearance resolution between the installation default, a forced mode,
//! and a user's (or anonymous device's) own preference.

use domain_settings::{Branding, ThemeMode, resolve_theme};

/// Resolve the mode to apply for a saved user preference, if any.
///
/// A forced mode wins over everything; otherwise the user's choice wins
/// over the installation default; a disabled mode falls back to an enabled
/// one. `ThemeMode::System` passes through: the client maps it to the
/// operating system's preference when rendering.
#[must_use]
pub fn resolve_appearance(user_preference: Option<ThemeMode>, branding: &Branding) -> ThemeMode {
    resolve_theme(
        branding.default_theme(),
        branding.forced_theme(),
        user_preference,
        branding.light_enabled(),
        branding.dark_enabled(),
    )
}

/// Resolve the effective theme from a user's stored profile appearance.
#[must_use]
pub fn effective_theme(user_preference: Option<ThemeMode>, branding: &Branding) -> ThemeMode {
    resolve_appearance(user_preference, branding)
}
