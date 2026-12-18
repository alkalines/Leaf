//! Notification delivery: resolves the recipient, checks installation mail
//! settings and per-server preferences, and sends the message.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use domain_notifications::{
    NotificationEvent, NotificationKind, NotificationPreference, NotificationPreferenceRepository,
    NotificationSettings, Notifier,
};
use domain_platform::{EmailTemplate, EmailTemplateKind, EmailTemplateRepository, TemplateMailer};
use domain_users::UserRepository;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use leaf_kernel::mail::{Mailer, OutgoingMail};
/// Delivers notifications through the configured mail transport.
///
/// Every delivery failure, including a storage failure while reading settings
/// or preferences, is logged and swallowed: triggering actions never fail
/// because a notification could not be sent.
pub struct NotificationService {
    users: Arc<dyn UserRepository>,
    preferences: Arc<dyn NotificationPreferenceRepository>,
    settings: Arc<dyn NotificationSettings>,
    mailer: Arc<dyn Mailer>,
    templates: Arc<dyn EmailTemplateRepository>,
}

impl NotificationService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        preferences: Arc<dyn NotificationPreferenceRepository>,
        settings: Arc<dyn NotificationSettings>,
        mailer: Arc<dyn Mailer>,
        templates: Arc<dyn EmailTemplateRepository>,
    ) -> Self {
        Self {
            users,
            preferences,
            settings,
            mailer,
            templates,
        }
    }

    /// The preference for a user and server, defaulting to both disabled.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn preferences(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<NotificationPreference, DomainError> {
        Ok(self
            .preferences
            .find(user_id, server_id)
            .await?
            .unwrap_or_else(|| NotificationPreference::new(user_id, server_id)))
    }

    /// Store a user's notification choices for one server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn update_preferences(
        &self,
        user_id: UserId,
        server_id: ServerId,
        manual_backup_notifications: bool,
        scheduled_backup_notifications: bool,
    ) -> Result<NotificationPreference, DomainError> {
        let mut preference = self.preferences(user_id, server_id).await?;
        preference.set_manual_backup_notifications(manual_backup_notifications);
        preference.set_scheduled_backup_notifications(scheduled_backup_notifications);
        self.preferences.save(&preference).await?;
        Ok(preference)
    }

    /// Send one notification, applying every gate before the transport is
    /// called.
    async fn deliver(
        &self,
        recipient: UserId,
        event: NotificationEvent,
    ) -> Result<(), DomainError> {
        let kind = event.kind();
        if !self.settings.mail_enabled().await? {
            return Ok(());
        }
        if !self.settings.event_enabled(kind).await? {
            return Ok(());
        }

        let Some(user) = self.users.find_by_id(recipient).await? else {
            return Ok(());
        };
        if event.requires_verified_email() && !user.email_verified() {
            return Ok(());
        }
        if is_backup_kind(kind)
            && let Some(server_id) = event.server_id()
        {
            let preference = self.preferences(recipient, server_id).await?;
            if !preference.allows(kind) {
                return Ok(());
            }
        }

        let template = self.template_for(template_kind(&event)).await?;
        let rendered = template.render(&template_variables(&event));
        let mail = OutgoingMail::new(
            user.email().as_str().to_owned(),
            rendered.subject,
            rendered.body,
        )?;
        self.mailer.send(&mail).await?;
        Ok(())
    }

    async fn template_for(&self, kind: EmailTemplateKind) -> Result<EmailTemplate, DomainError> {
        if let Some(template) = self
            .templates
            .list()
            .await?
            .into_iter()
            .find(|template| template.kind() == kind)
        {
            return Ok(template);
        }
        kind.default_template()
    }

    async fn deliver_template(
        &self,
        recipient: UserId,
        kind: EmailTemplateKind,
        variables: BTreeMap<String, String>,
    ) -> Result<(), DomainError> {
        let Some(user) = self.users.find_by_id(recipient).await? else {
            return Ok(());
        };
        let template = self.template_for(kind).await?;
        let rendered = template.render(&variables);
        let mail = OutgoingMail::new(
            user.email().as_str().to_owned(),
            rendered.subject,
            rendered.body,
        )?;
        self.mailer.send(&mail).await?;
        Ok(())
    }
}

fn template_kind(event: &NotificationEvent) -> EmailTemplateKind {
    match event {
        NotificationEvent::AccountCreated => EmailTemplateKind::AccountCreated,
        NotificationEvent::PasswordChanged => EmailTemplateKind::PasswordChanged,
        NotificationEvent::SubuserAdded { .. } => EmailTemplateKind::SubuserAdded,
        NotificationEvent::SubuserRemoved { .. } => EmailTemplateKind::SubuserRemoved,
        NotificationEvent::InstallCompleted { .. } => EmailTemplateKind::InstallCompleted,
        NotificationEvent::ReinstallCompleted { .. } => EmailTemplateKind::ReinstallCompleted,
        NotificationEvent::ManualBackupCompleted { .. }
        | NotificationEvent::ScheduledBackupCompleted { .. } => EmailTemplateKind::BackupResult,
        NotificationEvent::RestoreCompleted { .. } => EmailTemplateKind::RestoreCompleted,
        NotificationEvent::RestoreFailed { .. } => EmailTemplateKind::RestoreFailed,
    }
}

fn template_variables(event: &NotificationEvent) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    match event {
        NotificationEvent::AccountCreated | NotificationEvent::PasswordChanged => {}
        NotificationEvent::SubuserAdded { server_name, .. }
        | NotificationEvent::SubuserRemoved { server_name, .. }
        | NotificationEvent::InstallCompleted { server_name, .. }
        | NotificationEvent::ReinstallCompleted { server_name, .. }
        | NotificationEvent::RestoreCompleted { server_name, .. } => {
            variables.insert("server_name".to_owned(), server_name.clone());
            variables.insert("name".to_owned(), server_name.clone());
        }
        NotificationEvent::ManualBackupCompleted {
            server_name,
            backup,
            ..
        }
        | NotificationEvent::ScheduledBackupCompleted {
            server_name,
            backup,
            ..
        } => {
            variables.insert("server_name".to_owned(), server_name.clone());
            variables.insert("name".to_owned(), backup.clone());
            variables.insert("status".to_owned(), "completed".to_owned());
            variables.insert("error".to_owned(), String::new());
        }
        NotificationEvent::RestoreFailed {
            server_name,
            reason,
            ..
        } => {
            variables.insert("server_name".to_owned(), server_name.clone());
            variables.insert("name".to_owned(), server_name.clone());
            variables.insert("reason".to_owned(), reason.clone());
            variables.insert("error".to_owned(), reason.clone());
        }
    }
    variables
}

fn is_backup_kind(kind: NotificationKind) -> bool {
    matches!(
        kind,
        NotificationKind::ManualBackupCompleted | NotificationKind::ScheduledBackupCompleted
    )
}

#[async_trait]
impl Notifier for NotificationService {
    async fn notify(&self, recipient: UserId, event: NotificationEvent) {
        let kind = event.kind().as_str();
        if let Err(error) = self.deliver(recipient, event).await {
            tracing::warn!(
                %recipient,
                kind,
                error = %error,
                "notification delivery failed"
            );
        }
    }
}

#[async_trait]
impl TemplateMailer for NotificationService {
    async fn send_template(
        &self,
        recipient: UserId,
        kind: EmailTemplateKind,
        variables: BTreeMap<String, String>,
    ) {
        if let Err(error) = self.deliver_template(recipient, kind, variables).await {
            tracing::warn!(
                %recipient,
                kind = kind.as_str(),
                error = %error,
                "template mail delivery failed"
            );
        }
    }
}
