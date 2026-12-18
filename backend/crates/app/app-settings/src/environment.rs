//! Process-environment overrides and lock flags for panel settings.

use std::collections::BTreeMap;

use domain_settings::{PANEL_SETTING_KEYS, PanelSettings};
use leaf_kernel::error::DomainError;

/// The mail setting keys the environment may lock.
pub const MAIL_SETTING_KEYS: &[&str] = &[
    "mail.transport",
    "mail.host",
    "mail.port",
    "mail.username",
    "mail.password",
    "mail.from_address",
];

/// The environment variable name that locks one setting key.
#[must_use]
pub fn env_name(key: &str) -> String {
    let mut name = String::from("APP_");
    for character in key.chars() {
        match character {
            '.' | '-' => name.push('_'),
            other => name.extend(other.to_uppercase()),
        }
    }
    name
}

/// The panel's configuration environment: demo mode, a read-only source, and
/// per-setting overrides from the process environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsEnvironment {
    demo_mode: bool,
    read_only: bool,
    overrides: BTreeMap<String, String>,
}

impl SettingsEnvironment {
    /// Build an environment from its flags and explicit key overrides.
    #[must_use]
    pub fn new(demo_mode: bool, read_only: bool, overrides: BTreeMap<String, String>) -> Self {
        Self {
            demo_mode,
            read_only,
            overrides,
        }
    }
    #[must_use]
    pub fn from_process(demo_mode: bool, read_only: bool) -> Self {
        let mut overrides = BTreeMap::new();
        for key in PANEL_SETTING_KEYS.iter().chain(MAIL_SETTING_KEYS) {
            if let Ok(value) = std::env::var(env_name(key)) {
                overrides.insert((*key).to_owned(), value);
            }
        }
        Self {
            demo_mode: demo_mode || env_flag("APP_DEMO_MODE"),
            read_only: read_only || env_flag("APP_SETTINGS_READ_ONLY"),
            overrides,
        }
    }

    /// Whether the panel runs in demo mode.
    #[must_use]
    pub fn demo_mode(&self) -> bool {
        self.demo_mode
    }

    /// Whether the configuration source is marked read-only.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// The explicit overrides keyed by setting key.
    #[must_use]
    pub fn overrides(&self) -> &BTreeMap<String, String> {
        &self.overrides
    }

    /// Whether the environment defines `key`.
    #[must_use]
    pub fn is_locked(&self, key: &str) -> bool {
        self.overrides.contains_key(key)
    }

    /// Whether any setting is locked by the environment.
    #[must_use]
    pub fn has_overrides(&self) -> bool {
        !self.overrides.is_empty()
    }

    /// Set one explicit override.
    pub fn set_override(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.overrides.insert(key.into(), value.into());
    }

    /// Remove one explicit override.
    pub fn clear_override(&mut self, key: &str) {
        self.overrides.remove(key);
    }

    /// Set the demo mode flag.
    pub fn set_demo_mode(&mut self, demo_mode: bool) {
        self.demo_mode = demo_mode;
    }

    /// Set the read-only flag.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Apply the panel setting overrides to a settings value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an override is malformed.
    pub fn apply_to(&self, settings: &mut PanelSettings) -> Result<(), DomainError> {
        for (key, value) in &self.overrides {
            if MAIL_SETTING_KEYS.contains(&key.as_str()) {
                continue;
            }
            settings.set_from_key(key, value)?;
        }
        settings.validate()
    }

    /// The mail setting overrides keyed by setting key.
    #[must_use]
    pub fn mail_overrides(&self) -> BTreeMap<String, String> {
        self.overrides
            .iter()
            .filter(|(key, _)| MAIL_SETTING_KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_settings::{DisplayUnits, MailNotification};

    #[test]
    fn env_names_are_prefixed_and_normalized() {
        assert_eq!(env_name("mail.host"), "APP_MAIL_HOST");
        assert_eq!(
            env_name("rate_limits.file-pull.limit"),
            "APP_RATE_LIMITS_FILE_PULL_LIMIT"
        );
        assert_eq!(
            env_name("mail_notifications.account_created"),
            "APP_MAIL_NOTIFICATIONS_ACCOUNT_CREATED"
        );
    }

    #[test]
    fn overrides_win_and_are_reported_as_locked() {
        let mut environment = SettingsEnvironment::default();
        environment.set_override("display_units", "decimal");
        environment.set_override("mail_notifications.account_created", "false");
        environment.set_override("client_databases_allow_random", "false");
        environment.set_override("mail.host", "smtp.env.test");
        let mut settings = PanelSettings::default();

        environment
            .apply_to(&mut settings)
            .expect("valid overrides");

        assert_eq!(settings.display_units(), DisplayUnits::Decimal);
        assert!(
            !settings
                .mail_notifications()
                .allows(MailNotification::AccountCreated)
        );
        assert!(environment.is_locked("display_units"));
        assert!(!settings.client_databases_allow_random());
        assert!(environment.is_locked("mail.host"));
        assert_eq!(
            environment
                .mail_overrides()
                .get("mail.host")
                .map(String::as_str),
            Some("smtp.env.test")
        );
    }
}
