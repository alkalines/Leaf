//! Installation mail settings read from the panel settings repository.

use std::sync::Arc;

use async_trait::async_trait;
use domain_notifications::{NotificationKind, NotificationSettings};
use domain_platform::PanelSettingsRepository;
use leaf_kernel::error::DomainError;

/// The panel setting key that turns mail notifications on or off.
pub const MAIL_NOTIFICATIONS_ENABLED_KEY: &str = "mail_notifications.enabled";
/// The prefix of the per-event mail notification toggles.
pub const EVENT_PREFIX: &str = "mail_notifications.";

/// The setting key that enables or disables one event kind.
#[must_use]
pub fn event_setting_key(kind: NotificationKind) -> String {
    format!("{EVENT_PREFIX}{}", kind.as_str())
}

/// [`NotificationSettings`] over the panel settings document.
pub struct PanelNotificationSettings {
    settings: Arc<dyn PanelSettingsRepository>,
}

impl PanelNotificationSettings {
    /// Build the adapter over the panel settings repository.
    #[must_use]
    pub fn new(settings: Arc<dyn PanelSettingsRepository>) -> Self {
        Self { settings }
    }
}

#[async_trait]
impl NotificationSettings for PanelNotificationSettings {
    async fn mail_enabled(&self) -> Result<bool, DomainError> {
        if let Some(setting) = self.settings.find(MAIL_NOTIFICATIONS_ENABLED_KEY).await?
            && !parse_bool(setting.value())
        {
            return Ok(false);
        }
        Ok(self.settings.load_email_settings().await?.is_some())
    }

    async fn event_enabled(&self, kind: NotificationKind) -> Result<bool, DomainError> {
        let Some(setting) = self.settings.find(&event_setting_key(kind)).await? else {
            return Ok(true);
        };
        Ok(parse_bool(setting.value()))
    }
}

fn parse_bool(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.eq_ignore_ascii_case("true") || trimmed == "1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_platform::EmailSettings;
    use domain_platform::MailTransport;
    use domain_platform::PanelSetting;
    use domain_platform::ports::InMemoryPanelSettingsRepository;

    fn adapter() -> (
        Arc<InMemoryPanelSettingsRepository>,
        PanelNotificationSettings,
    ) {
        let repository = Arc::new(InMemoryPanelSettingsRepository::default());
        let settings = PanelNotificationSettings::new(repository.clone());
        (repository, settings)
    }

    #[tokio::test]
    async fn mail_is_enabled_only_when_settings_exist_and_not_disabled() {
        let (repository, settings) = adapter();
        assert!(!settings.mail_enabled().await.expect("reads"));

        let email = EmailSettings::new(
            MailTransport::Smtp,
            "smtp.example.test".to_owned(),
            587,
            "mailer".to_owned(),
            "panel@example.test".to_owned(),
        )
        .expect("valid settings");
        repository.save_email_settings(&email).await.expect("saved");
        assert!(settings.mail_enabled().await.expect("reads"));

        let disabled = PanelSetting::new(
            MAIL_NOTIFICATIONS_ENABLED_KEY.to_owned(),
            "false".to_owned(),
            false,
        )
        .expect("valid setting");
        repository.save(&disabled).await.expect("saved");
        assert!(!settings.mail_enabled().await.expect("reads"));
    }

    #[tokio::test]
    async fn event_toggles_default_to_enabled_and_honour_false() {
        let (repository, settings) = adapter();
        assert!(
            settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );

        let key = event_setting_key(NotificationKind::AccountCreated);
        let disabled = PanelSetting::new(key, "false".to_owned(), false).expect("valid setting");
        repository.save(&disabled).await.expect("saved");
        assert!(
            !settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );
        assert!(
            settings
                .event_enabled(NotificationKind::InstallCompleted)
                .await
                .expect("reads")
        );
    }
}
