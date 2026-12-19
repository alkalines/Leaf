//! In-memory doubles for the notification ports, behind the `fakes` feature.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::event::{NotificationEvent, NotificationKind};
use crate::ports::{NotificationPreferenceRepository, NotificationSettings, Notifier};
use crate::preference::NotificationPreference;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`NotificationPreferenceRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryNotificationPreferenceRepository {
    preferences: Mutex<Vec<NotificationPreference>>,
}

#[async_trait]
impl NotificationPreferenceRepository for InMemoryNotificationPreferenceRepository {
    async fn find(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<Option<NotificationPreference>, DomainError> {
        Ok(lock(&self.preferences)
            .iter()
            .find(|preference| {
                preference.user_id() == user_id && preference.server_id() == server_id
            })
            .cloned())
    }

    async fn save(&self, preference: &NotificationPreference) -> Result<(), DomainError> {
        let mut preferences = lock(&self.preferences);
        preferences.retain(|stored| {
            stored.user_id() != preference.user_id() || stored.server_id() != preference.server_id()
        });
        preferences.push(preference.clone());
        Ok(())
    }
}

/// Installation mail settings held in memory: mail is off and every event is
/// enabled until a test changes it.
#[derive(Debug, Default)]
pub struct InMemoryNotificationSettings {
    mail_enabled: Mutex<bool>,
    disabled: Mutex<BTreeSet<NotificationKind>>,
}

impl InMemoryNotificationSettings {
    /// Enable or disable outgoing mail.
    pub fn set_mail_enabled(&self, enabled: bool) {
        *lock(&self.mail_enabled) = enabled;
    }

    /// Enable or disable one event kind.
    pub fn set_event_enabled(&self, kind: NotificationKind, enabled: bool) {
        let mut disabled = lock(&self.disabled);
        if enabled {
            disabled.remove(&kind);
        } else {
            disabled.insert(kind);
        }
    }
}

#[async_trait]
impl NotificationSettings for InMemoryNotificationSettings {
    async fn mail_enabled(&self) -> Result<bool, DomainError> {
        Ok(*lock(&self.mail_enabled))
    }

    async fn event_enabled(&self, kind: NotificationKind) -> Result<bool, DomainError> {
        Ok(!lock(&self.disabled).contains(&kind))
    }
}

/// A [`Notifier`] that records every event it receives.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    delivered: Mutex<Vec<(UserId, NotificationEvent)>>,
}

impl RecordingNotifier {
    /// Every event delivered so far.
    #[must_use]
    pub fn delivered(&self) -> Vec<(UserId, NotificationEvent)> {
        lock(&self.delivered).clone()
    }

    /// Every event delivered to one recipient.
    #[must_use]
    pub fn delivered_to(&self, recipient: UserId) -> Vec<NotificationEvent> {
        lock(&self.delivered)
            .iter()
            .filter(|(user, _)| *user == recipient)
            .map(|(_, event)| event.clone())
            .collect()
    }
}

#[async_trait]
impl Notifier for RecordingNotifier {
    async fn notify(&self, recipient: UserId, event: NotificationEvent) {
        lock(&self.delivered).push((recipient, event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn settings_default_to_mail_off_and_events_on() {
        let settings = InMemoryNotificationSettings::default();
        assert!(!settings.mail_enabled().await.expect("reads"));
        assert!(
            settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );
        settings.set_event_enabled(NotificationKind::AccountCreated, false);
        assert!(
            !settings
                .event_enabled(NotificationKind::AccountCreated)
                .await
                .expect("reads")
        );
    }

    #[tokio::test]
    async fn recording_notifier_records_by_recipient() {
        let notifier = RecordingNotifier::default();
        let user = UserId::new();
        notifier
            .notify(user, NotificationEvent::AccountCreated)
            .await;
        assert_eq!(
            notifier.delivered_to(user),
            vec![NotificationEvent::AccountCreated]
        );
    }
}
