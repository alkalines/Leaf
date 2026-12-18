//! Installation mail settings read from the panel settings document.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use domain_notifications::{NotificationKind, NotificationSettings};
use domain_platform::PanelSettingsRepository;
use domain_settings::{MailNotification, PANEL_SETTING_KEYS, PanelSettings, SettingsRepository};
use leaf_kernel::error::DomainError;

/// The panel setting key that turns mail notifications on or off.
pub const MAIL_NOTIFICATIONS_ENABLED_KEY: &str = "mail_notifications.enabled";
/// The prefix of the per-event mail notification toggles.
pub const EVENT_PREFIX: &str = "mail_notifications.";

/// The setting key that enables or disables one event kind.
#[must_use]
pub fn event_setting_key(kind: NotificationKind) -> String {
    let toggle = match kind {
        NotificationKind::AccountCreated => "account_created",
        NotificationKind::PasswordChanged => "password_changed",
        NotificationKind::SubuserAdded => "subuser_added",
        NotificationKind::SubuserRemoved => "subuser_removed",
        NotificationKind::InstallCompleted => "install_completed",
        NotificationKind::ReinstallCompleted => "reinstall_completed",
        NotificationKind::ManualBackupCompleted | NotificationKind::ScheduledBackupCompleted => {
            "backup_completed"
        }
        NotificationKind::RestoreCompleted => "restore_completed",
        NotificationKind::RestoreFailed => "restore_failed",
    };
    format!("{EVENT_PREFIX}{toggle}")
}

/// [`NotificationSettings`] over the panel settings document.
pub struct PanelNotificationSettings {
    panel: Arc<dyn SettingsRepository>,
    email: Arc<dyn PanelSettingsRepository>,
    overrides: BTreeMap<String, String>,
}

impl PanelNotificationSettings {
    /// Build the adapter over the panel settings document and the mail
    /// transport settings.
    #[must_use]
    pub fn new(
        panel: Arc<dyn SettingsRepository>,
        email: Arc<dyn PanelSettingsRepository>,
    ) -> Self {
        Self {
            panel,
            email,
            overrides: BTreeMap::new(),
        }
    }

    /// Apply process-environment overrides to the panel settings read here.
    #[must_use]
    pub fn with_overrides(mut self, overrides: BTreeMap<String, String>) -> Self {
        self.overrides = overrides;
        self
    }

    async fn panel_settings(&self) -> Result<PanelSettings, DomainError> {
        let mut settings = self.panel.load_panel_settings().await?;
        for (key, value) in &self.overrides {
            if PANEL_SETTING_KEYS.contains(&key.as_str()) {
                settings.set_from_key(key, value)?;
            }
        }
        Ok(settings)
    }
}

#[async_trait]
impl NotificationSettings for PanelNotificationSettings {
    async fn mail_enabled(&self) -> Result<bool, DomainError> {
        let settings = self.panel_settings().await?;
        if !settings.mail_notifications().enabled() {
            return Ok(false);
        }
        Ok(self.email.load_email_settings().await?.is_some())
    }

    async fn event_enabled(&self, kind: NotificationKind) -> Result<bool, DomainError> {
        let settings = self.panel_settings().await?;
        let mail = settings.mail_notifications();
        let enabled = match kind {
            NotificationKind::AccountCreated => mail.allows(MailNotification::AccountCreated),
            NotificationKind::PasswordChanged => mail.enabled(),
            NotificationKind::SubuserAdded => mail.allows(MailNotification::SubuserAdded),
            NotificationKind::SubuserRemoved => mail.allows(MailNotification::SubuserRemoved),
            NotificationKind::InstallCompleted => mail.allows(MailNotification::InstallCompleted),
            NotificationKind::ReinstallCompleted => {
                mail.allows(MailNotification::ReinstallCompleted)
            }
            NotificationKind::ManualBackupCompleted
            | NotificationKind::ScheduledBackupCompleted => {
                mail.allows(MailNotification::BackupCompleted)
            }
            NotificationKind::RestoreCompleted => mail.allows(MailNotification::RestoreCompleted),
            NotificationKind::RestoreFailed => mail.allows(MailNotification::RestoreFailed),
        };
        Ok(enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_platform::EmailSettings;
    use domain_platform::MailTransport;
    use domain_platform::ports::InMemoryPanelSettingsRepository;
    use domain_settings::MailNotificationsUpdate;
    use domain_settings::PanelSettingsUpdate;
    use domain_settings::fakes::InMemorySettingsRepository;

    struct Fixture {
        panel: Arc<InMemorySettingsRepository>,
        email: Arc<InMemoryPanelSettingsRepository>,
        settings: PanelNotificationSettings,
    }

    fn adapter() -> Fixture {
        let panel = Arc::new(InMemorySettingsRepository::default());
        let email = Arc::new(InMemoryPanelSettingsRepository::default());
        let settings = PanelNotificationSettings::new(panel.clone(), email.clone());
        Fixture {
            panel,
            email,
            settings,
        }
    }

    async fn update_mail(fixture: &Fixture, mail: MailNotificationsUpdate) {
        let current = fixture.panel.load_panel_settings().await.expect("reads");
        let next = current
            .apply(&PanelSettingsUpdate {
                mail_notifications: Some(mail),
                ..PanelSettingsUpdate::default()
            })
            .expect("valid update");
        fixture
            .panel
            .save_panel_settings(&next)
            .await
            .expect("saved");
    }

    #[tokio::test]
    async fn mail_is_enabled_only_when_transport_exists_and_master_toggle_is_on() {
        let fixture = adapter();
        assert!(!fixture.settings.mail_enabled().await.expect("reads"));

        let email = EmailSettings::new(
            MailTransport::Smtp,
            "smtp.example.test".to_owned(),
            587,
            "mailer".to_owned(),
            "panel@example.test".to_owned(),
        )
        .expect("valid settings");
        fixture
            .email
            .save_email_settings(&email)
            .await
            .expect("saved");
        assert!(fixture.settings.mail_enabled().await.expect("reads"));

        update_mail(
            &fixture,
            MailNotificationsUpdate {
                enabled: Some(false),
                ..MailNotificationsUpdate::default()
            },
        )
        .await;
        assert!(!fixture.settings.mail_enabled().await.expect("reads"));
    }

    #[tokio::test]
    async fn event_toggles_default_to_enabled_and_honour_panel_settings() {
        let fixture = adapter();
        assert!(
            fixture
                .settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );

        update_mail(
            &fixture,
            MailNotificationsUpdate {
                account_created: Some(false),
                ..MailNotificationsUpdate::default()
            },
        )
        .await;
        assert!(
            !fixture
                .settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );
        assert!(
            fixture
                .settings
                .event_enabled(NotificationKind::InstallCompleted)
                .await
                .expect("reads")
        );
    }

    #[tokio::test]
    async fn backup_and_restore_toggles_gate_their_events() {
        let fixture = adapter();
        update_mail(
            &fixture,
            MailNotificationsUpdate {
                backup_completed: Some(false),
                restore_completed: Some(false),
                restore_failed: Some(false),
                ..MailNotificationsUpdate::default()
            },
        )
        .await;

        for kind in [
            NotificationKind::ManualBackupCompleted,
            NotificationKind::ScheduledBackupCompleted,
            NotificationKind::RestoreCompleted,
            NotificationKind::RestoreFailed,
        ] {
            assert!(
                !fixture.settings.event_enabled(kind).await.expect("reads"),
                "{kind:?} is gated"
            );
        }
        assert!(
            fixture
                .settings
                .event_enabled(NotificationKind::SubuserAdded)
                .await
                .expect("reads")
        );
    }

    #[tokio::test]
    async fn master_toggle_off_disables_every_event() {
        let fixture = adapter();
        update_mail(
            &fixture,
            MailNotificationsUpdate {
                enabled: Some(false),
                ..MailNotificationsUpdate::default()
            },
        )
        .await;
        for kind in NotificationKind::all() {
            assert!(
                !fixture.settings.event_enabled(kind).await.expect("reads"),
                "{kind:?} is gated by the master toggle"
            );
        }
    }
}
