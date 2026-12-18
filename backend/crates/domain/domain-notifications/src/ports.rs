//! The notification ports: preference storage, installation settings, and the
//! notifier.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::event::{NotificationEvent, NotificationKind};
use crate::preference::NotificationPreference;

/// Storage for per-user, per-server notification preferences.
#[async_trait]
pub trait NotificationPreferenceRepository: Send + Sync {
    /// Find the preference stored for a user and server.
    async fn find(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<Option<NotificationPreference>, DomainError>;

    /// Store a preference, replacing the one for the same user and server.
    async fn save(&self, preference: &NotificationPreference) -> Result<(), DomainError>;
}

/// Installation mail settings that gate notification delivery.
#[async_trait]
pub trait NotificationSettings: Send + Sync {
    /// Whether outgoing mail is enabled.
    async fn mail_enabled(&self) -> Result<bool, DomainError>;

    /// Whether the installation enables mail for the event kind.
    async fn event_enabled(&self, kind: NotificationKind) -> Result<bool, DomainError>;
}

/// Delivers a notification to one recipient.
///
/// The contract is infallible: an implementation logs delivery failures and
/// swallows them, so a notification can never fail the action that triggered
/// it.
#[async_trait]
pub trait Notifier: Send + Sync {
    /// Deliver the event to the recipient, ignoring delivery failures after
    /// logging them.
    async fn notify(&self, recipient: UserId, event: NotificationEvent);
}

/// Run the [`NotificationPreferenceRepository`] contract against one
/// implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_notification_preference_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn NotificationPreferenceRepository>>,
{
    let repository = build().await;
    let user = UserId::new();
    let other_user = UserId::new();
    let server = ServerId::new();
    let other_server = ServerId::new();

    assert_eq!(
        repository
            .find(user, server)
            .await
            .expect("lookup succeeds"),
        None
    );

    let mut preference = NotificationPreference::new(user, server);
    preference.set_manual_backup_notifications(true);
    repository.save(&preference).await.expect("save succeeds");
    assert_eq!(
        repository
            .find(user, server)
            .await
            .expect("lookup succeeds"),
        Some(preference.clone())
    );

    let mut updated = preference.clone();
    updated.set_scheduled_backup_notifications(true);
    repository.save(&updated).await.expect("update succeeds");
    assert_eq!(
        repository
            .find(user, server)
            .await
            .expect("lookup succeeds"),
        Some(updated)
    );

    assert_eq!(
        repository
            .find(other_user, server)
            .await
            .expect("lookup succeeds"),
        None
    );
    assert_eq!(
        repository
            .find(user, other_server)
            .await
            .expect("lookup succeeds"),
        None
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryNotificationPreferenceRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_notification_preference_contract(|| async {
            let repository: Arc<dyn NotificationPreferenceRepository> =
                Arc::new(InMemoryNotificationPreferenceRepository::default());
            repository
        })
        .await;
    }
}
