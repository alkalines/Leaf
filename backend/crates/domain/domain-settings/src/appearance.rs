//! Theme modes and resolution between defaults, forces, and user choices.

use serde::{Deserialize, Serialize};

/// A theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    /// Follow the operating system.
    System,
    /// The light palette.
    Light,
    /// The dark palette.
    Dark,
}

impl ThemeMode {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// Resolve the mode the interface should apply.
///
/// A forced mode wins over everything; otherwise the user's choice wins over
/// the installation default; and a disabled mode falls back to an enabled one.
#[must_use]
pub fn resolve_theme(
    default_theme: ThemeMode,
    forced_theme: Option<ThemeMode>,
    user_choice: Option<ThemeMode>,
    light_enabled: bool,
    dark_enabled: bool,
) -> ThemeMode {
    let chosen = forced_theme.or(user_choice).unwrap_or(default_theme);

    match chosen {
        ThemeMode::Light if !light_enabled => fallback(light_enabled, dark_enabled),
        ThemeMode::Dark if !dark_enabled => fallback(light_enabled, dark_enabled),
        other => other,
    }
}

fn fallback(light_enabled: bool, dark_enabled: bool) -> ThemeMode {
    if light_enabled {
        ThemeMode::Light
    } else if dark_enabled {
        ThemeMode::Dark
    } else {
        ThemeMode::System
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forced_mode_wins_over_a_user_choice() {
        assert_eq!(
            resolve_theme(
                ThemeMode::System,
                Some(ThemeMode::Dark),
                Some(ThemeMode::Light),
                true,
                true,
            ),
            ThemeMode::Dark
        );
    }

    #[test]
    fn a_user_choice_wins_over_the_default() {
        assert_eq!(
            resolve_theme(ThemeMode::Light, None, Some(ThemeMode::Dark), true, true,),
            ThemeMode::Dark
        );
    }

    #[test]
    fn a_disabled_mode_falls_back() {
        assert_eq!(
            resolve_theme(ThemeMode::Light, None, Some(ThemeMode::Dark), true, false,),
            ThemeMode::Light
        );
    }

    #[test]
    fn the_default_applies_without_a_choice() {
        assert_eq!(
            resolve_theme(ThemeMode::Dark, None, None, true, true),
            ThemeMode::Dark
        );
    }
}
