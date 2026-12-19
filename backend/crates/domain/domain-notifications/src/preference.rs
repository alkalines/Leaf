//! Per-user, per-server notification preferences.

use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::event::NotificationKind;

/// What one user chose to receive for one server.
///
/// Both switches default to disabled and the record is keyed by user and
/// server, so changing one user's choice never affects another user or
/// another server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationPreference {
    user_id: UserId,
    server_id: ServerId,
    manual_backup_notifications: bool,
    scheduled_backup_notifications: bool,
}

impl NotificationPreference {
    /// Build the default preference for a user and server: both disabled.
    #[must_use]
    pub fn new(user_id: UserId, server_id: ServerId) -> Self {
        Self {
            user_id,
            server_id,
            manual_backup_notifications: false,
            scheduled_backup_notifications: false,
        }
    }

    /// The user the preference belongs to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The server the preference applies to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// Whether manual backup completions notify this user.
    #[must_use]
    pub fn manual_backup_notifications(&self) -> bool {
        self.manual_backup_notifications
    }

    /// Whether scheduled backup completions notify this user.
    #[must_use]
    pub fn scheduled_backup_notifications(&self) -> bool {
        self.scheduled_backup_notifications
    }

    /// Enable or disable manual backup notifications.
    pub fn set_manual_backup_notifications(&mut self, enabled: bool) {
        self.manual_backup_notifications = enabled;
    }

    /// Enable or disable scheduled backup notifications.
    pub fn set_scheduled_backup_notifications(&mut self, enabled: bool) {
        self.scheduled_backup_notifications = enabled;
    }

    /// Whether the preference allows the kind.
    ///
    /// Only backup completion kinds consult the preference; every other kind
    /// is allowed and is gated by the installation mail settings instead.
    #[must_use]
    pub fn allows(&self, kind: NotificationKind) -> bool {
        match kind {
            NotificationKind::ManualBackupCompleted => self.manual_backup_notifications,
            NotificationKind::ScheduledBackupCompleted => self.scheduled_backup_notifications,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_disabled_and_independent() {
        let user = UserId::new();
        let server = ServerId::new();
        let mut preference = NotificationPreference::new(user, server);
        assert!(!preference.manual_backup_notifications());
        assert!(!preference.scheduled_backup_notifications());
        assert!(!preference.allows(NotificationKind::ManualBackupCompleted));
        assert!(!preference.allows(NotificationKind::ScheduledBackupCompleted));
        assert!(preference.allows(NotificationKind::InstallCompleted));

        preference.set_manual_backup_notifications(true);
        assert!(preference.manual_backup_notifications());
        assert!(!preference.scheduled_backup_notifications());
        assert!(preference.allows(NotificationKind::ManualBackupCompleted));
        assert!(!preference.allows(NotificationKind::ScheduledBackupCompleted));
    }
}
