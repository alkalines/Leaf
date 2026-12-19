//! Notification dispatch scenarios: every event kind, mail configuration,
//! per-server preferences, verified recipients, template rendering, and
//! failure isolation.

use std::sync::Arc;

use app_notifications::{NotificationService, PanelNotificationSettings};
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings, RecordingNotifier,
};
use domain_notifications::{
    NotificationEvent, NotificationKind, NotificationPreferenceRepository, Notifier,
};
use domain_platform::ports::InMemoryEmailTemplateRepository;
use domain_platform::{
    EmailSettings, EmailTemplate, EmailTemplateId, EmailTemplateKind, EmailTemplateRepository as _,
    MailTransport, PanelSettingsRepository as _, TemplateMailer as _,
};
use domain_settings::fakes::InMemorySettingsRepository;
use domain_settings::{MailNotificationsUpdate, PanelSettingsUpdate, SettingsRepository as _};
use domain_users::{PasswordHash, User, UserRepository};
use leaf_kernel::fakes::RecordingMailer;
use leaf_kernel::id::{ServerId, UserId};

struct Fixture {
    service: Arc<NotificationService>,
    users: Arc<domain_users::fakes::InMemoryUserRepository>,
    preferences: Arc<InMemoryNotificationPreferenceRepository>,
    settings: Arc<InMemoryNotificationSettings>,
    mailer: Arc<RecordingMailer>,
    templates: Arc<InMemoryEmailTemplateRepository>,
}

fn fixture() -> Fixture {
    let users = Arc::new(domain_users::fakes::InMemoryUserRepository::default());
    let preferences = Arc::new(InMemoryNotificationPreferenceRepository::default());
    let settings = Arc::new(InMemoryNotificationSettings::default());
    let mailer = Arc::new(RecordingMailer::default());
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    let service = Arc::new(NotificationService::new(
        users.clone(),
        preferences.clone(),
        settings.clone(),
        mailer.clone(),
        templates.clone(),
    ));
    Fixture {
        service,
        users,
        preferences,
        settings,
        mailer,
        templates,
    }
}

async fn user(fixture: &Fixture, email: &str, verified: bool) -> User {
    let mut user = User::new(
        UserId::new(),
        email.parse().expect("a valid email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid hash"),
        false,
    );
    if verified {
        user.verify_email();
    }
    fixture
        .users
        .create(&user)
        .await
        .expect("the user is stored");
    user
}

fn server() -> (ServerId, String) {
    (ServerId::new(), "alpha".to_owned())
}

#[tokio::test]
async fn every_event_kind_is_delivered_with_its_details() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", true).await;
    let (server_id, server_name) = server();
    let events = vec![
        NotificationEvent::AccountCreated,
        NotificationEvent::PasswordChanged,
        NotificationEvent::SubuserAdded {
            server_id,
            server_name: server_name.clone(),
        },
        NotificationEvent::SubuserRemoved {
            server_id,
            server_name: server_name.clone(),
        },
        NotificationEvent::InstallCompleted {
            server_id,
            server_name: server_name.clone(),
        },
        NotificationEvent::ReinstallCompleted {
            server_id,
            server_name: server_name.clone(),
        },
        NotificationEvent::ManualBackupCompleted {
            server_id,
            server_name: server_name.clone(),
            backup: "alpha-manual.tar".to_owned(),
        },
        NotificationEvent::ScheduledBackupCompleted {
            server_id,
            server_name: server_name.clone(),
            backup: "alpha-scheduled.tar".to_owned(),
        },
        NotificationEvent::RestoreCompleted {
            server_id,
            server_name: server_name.clone(),
        },
        NotificationEvent::RestoreFailed {
            server_id,
            server_name,
            reason: "disk full".to_owned(),
        },
    ];

    for event in &events {
        if event.kind() == NotificationKind::ManualBackupCompleted
            || event.kind() == NotificationKind::ScheduledBackupCompleted
        {
            fixture
                .service
                .update_preferences(recipient.id(), server_id, true, true)
                .await
                .expect("preferences save");
        }
        fixture.service.notify(recipient.id(), event.clone()).await;
    }

    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), events.len());
    assert!(messages.iter().all(|mail| mail.to == "owner@example.test"));
    let bodies: Vec<&str> = messages.iter().map(|mail| mail.body.as_str()).collect();
    assert!(bodies.iter().any(|body| body.contains("alpha")));
    assert!(bodies.iter().any(|body| body.contains("alpha-manual.tar")));
    assert!(
        bodies
            .iter()
            .any(|body| body.contains("alpha-scheduled.tar"))
    );
    assert!(bodies.iter().any(|body| body.contains("disk full")));
    assert_eq!(
        messages[0].subject, "Your account was created",
        "the first event keeps its subject"
    );
    assert_eq!(
        messages[1].subject, "Your password was changed",
        "the password event keeps its subject"
    );
}

#[tokio::test]
async fn mail_disabled_skips_every_notification() {
    let fixture = fixture();
    let recipient = user(&fixture, "owner@example.test", true).await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::AccountCreated)
        .await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::PasswordChanged)
        .await;
    assert_eq!(fixture.mailer.messages(), Vec::new());
}

#[tokio::test]
async fn disabled_event_toggle_skips_only_that_event() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    fixture
        .settings
        .set_event_enabled(NotificationKind::AccountCreated, false);
    let recipient = user(&fixture, "owner@example.test", true).await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::AccountCreated)
        .await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::PasswordChanged)
        .await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "Your password was changed");
}

#[tokio::test]
async fn unverified_recipient_is_skipped_except_for_account_creation() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", false).await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::AccountCreated)
        .await;
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::PasswordChanged)
        .await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "Your account was created");
}

#[tokio::test]
async fn manual_backup_notifications_default_disabled_and_apply_per_server() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", true).await;
    let (server_a, name_a) = (ServerId::new(), "alpha".to_owned());
    let (server_b, name_b) = (ServerId::new(), "beta".to_owned());

    fixture
        .service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id: server_a,
                server_name: name_a.clone(),
                backup: "a-1.tar".to_owned(),
            },
        )
        .await;
    assert!(
        fixture.mailer.messages().is_empty(),
        "manual backup notifications default to disabled"
    );

    fixture
        .service
        .update_preferences(recipient.id(), server_a, true, false)
        .await
        .expect("preferences save");
    fixture
        .service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id: server_a,
                server_name: name_a,
                backup: "a-2.tar".to_owned(),
            },
        )
        .await;
    fixture
        .service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id: server_b,
                server_name: name_b,
                backup: "b-1.tar".to_owned(),
            },
        )
        .await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].body.contains("a-2.tar"));

    fixture
        .service
        .update_preferences(recipient.id(), server_a, false, false)
        .await
        .expect("preferences save");
    fixture
        .service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id: server_a,
                server_name: "alpha".to_owned(),
                backup: "a-3.tar".to_owned(),
            },
        )
        .await;
    assert_eq!(
        fixture.mailer.messages().len(),
        1,
        "disabling manual backup notifications stops delivery"
    );
}

#[tokio::test]
async fn scheduled_backup_preference_is_per_user_and_per_kind() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let first = user(&fixture, "first@example.test", true).await;
    let second = user(&fixture, "second@example.test", true).await;
    let (server_id, server_name) = server();

    fixture
        .service
        .update_preferences(first.id(), server_id, true, true)
        .await
        .expect("preferences save");
    fixture
        .service
        .update_preferences(second.id(), server_id, false, true)
        .await
        .expect("preferences save");

    fixture
        .service
        .update_preferences(first.id(), server_id, true, false)
        .await
        .expect("preferences save");

    let second_stored = fixture
        .preferences
        .find(second.id(), server_id)
        .await
        .expect("lookup")
        .expect("stored");
    assert!(
        second_stored.scheduled_backup_notifications(),
        "one user's change leaves another user's preference intact"
    );

    let event = NotificationEvent::ScheduledBackupCompleted {
        server_id,
        server_name,
        backup: "nightly.tar".to_owned(),
    };
    fixture.service.notify(first.id(), event.clone()).await;
    fixture.service.notify(second.id(), event).await;

    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "second@example.test");
    assert!(messages[0].body.contains("nightly.tar"));

    let first_manual = NotificationEvent::ManualBackupCompleted {
        server_id,
        server_name: "alpha".to_owned(),
        backup: "manual.tar".to_owned(),
    };
    fixture.service.notify(first.id(), first_manual).await;
    assert_eq!(
        fixture.mailer.messages().len(),
        2,
        "manual and scheduled preferences are independent"
    );
}

#[tokio::test]
async fn delivery_failure_is_swallowed_and_unknown_recipient_is_ignored() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", true).await;
    fixture
        .mailer
        .fail_with(Some("the mail server rejected the message".to_owned()));
    fixture
        .service
        .notify(recipient.id(), NotificationEvent::PasswordChanged)
        .await;
    assert_eq!(fixture.mailer.messages(), Vec::new());

    fixture.mailer.fail_with(None);
    fixture
        .service
        .notify(UserId::new(), NotificationEvent::PasswordChanged)
        .await;
    assert_eq!(fixture.mailer.messages(), Vec::new());
}

#[tokio::test]
async fn preferences_default_disabled_and_update_round_trips() {
    let fixture = fixture();
    let user_id = UserId::new();
    let server_id = ServerId::new();
    let default = fixture
        .service
        .preferences(user_id, server_id)
        .await
        .expect("lookup");
    assert!(!default.manual_backup_notifications());
    assert!(!default.scheduled_backup_notifications());

    let updated = fixture
        .service
        .update_preferences(user_id, server_id, true, true)
        .await
        .expect("saved");
    assert!(updated.manual_backup_notifications());
    assert!(updated.scheduled_backup_notifications());
    assert_eq!(
        fixture
            .service
            .preferences(user_id, server_id)
            .await
            .expect("lookup"),
        updated
    );
    assert!(
        fixture
            .preferences
            .find(user_id, ServerId::new())
            .await
            .expect("lookup")
            .is_none()
    );
}

#[tokio::test]
async fn notifier_fake_records_delivery() {
    let notifier = RecordingNotifier::default();
    let recipient = UserId::new();
    notifier
        .notify(
            recipient,
            NotificationEvent::InstallCompleted {
                server_id: ServerId::new(),
                server_name: "alpha".to_owned(),
            },
        )
        .await;
    assert_eq!(notifier.delivered_to(recipient).len(), 1);
}

#[tokio::test]
async fn edited_template_changes_rendered_message_and_reset_restores_default() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", true).await;
    let (server_id, server_name) = server();

    let mut template = EmailTemplate::new(
        EmailTemplateId::new(),
        EmailTemplateKind::InstallCompleted,
        "Custom {{server_name}}".to_owned(),
        "Custom body for {{server_name}}".to_owned(),
    )
    .expect("valid template");
    fixture
        .templates
        .create(&template)
        .await
        .expect("template stored");

    let event = NotificationEvent::InstallCompleted {
        server_id,
        server_name: server_name.clone(),
    };
    fixture.service.notify(recipient.id(), event.clone()).await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "Custom alpha");
    assert_eq!(messages[0].body, "Custom body for alpha");

    template.reset_to_default();
    fixture
        .templates
        .update(&template)
        .await
        .expect("template reset");
    fixture.service.notify(recipient.id(), event).await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].subject, "Server alpha finished installing");
    assert_eq!(messages[1].body, "Server alpha finished installing.");
}

#[tokio::test]
async fn backup_notification_renders_the_backup_result_template_with_variables() {
    let fixture = fixture();
    fixture.settings.set_mail_enabled(true);
    let recipient = user(&fixture, "owner@example.test", true).await;
    let (server_id, server_name) = server();
    fixture
        .service
        .update_preferences(recipient.id(), server_id, true, true)
        .await
        .expect("preferences save");
    let template = EmailTemplate::new(
        EmailTemplateId::new(),
        EmailTemplateKind::BackupResult,
        "Backup {{name}} for {{server_name}}".to_owned(),
        "Backup {{name}} on {{server_name}} is {{status}}".to_owned(),
    )
    .expect("valid template");
    fixture
        .templates
        .create(&template)
        .await
        .expect("template stored");

    fixture
        .service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id,
                server_name,
                backup: "alpha-2026.tar".to_owned(),
            },
        )
        .await;
    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].subject, "Backup alpha-2026.tar for alpha");
    assert_eq!(
        messages[0].body,
        "Backup alpha-2026.tar on alpha is completed"
    );
}

#[tokio::test]
async fn panel_settings_backup_and_restore_toggles_gate_notifications() {
    let users = Arc::new(domain_users::fakes::InMemoryUserRepository::default());
    let preferences = Arc::new(InMemoryNotificationPreferenceRepository::default());
    let panel = Arc::new(InMemorySettingsRepository::default());
    let email = Arc::new(domain_platform::ports::InMemoryPanelSettingsRepository::default());
    email
        .save_email_settings(
            &EmailSettings::new(
                MailTransport::Smtp,
                "smtp.example.test".to_owned(),
                587,
                "mailer".to_owned(),
                "panel@example.test".to_owned(),
            )
            .expect("valid email settings"),
        )
        .await
        .expect("email settings saved");
    let mailer = Arc::new(RecordingMailer::default());
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    let service = Arc::new(NotificationService::new(
        users.clone(),
        preferences,
        Arc::new(PanelNotificationSettings::new(panel.clone(), email)),
        mailer.clone(),
        templates,
    ));
    let mut recipient = User::new(
        UserId::new(),
        "owner@example.test".parse().expect("a valid email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid hash"),
        false,
    );
    recipient.verify_email();
    users.create(&recipient).await.expect("user stored");
    let (server_id, server_name) = server();
    service
        .update_preferences(recipient.id(), server_id, true, true)
        .await
        .expect("preferences save");

    let current = panel.load_panel_settings().await.expect("reads");
    let next = current
        .apply(&PanelSettingsUpdate {
            mail_notifications: Some(MailNotificationsUpdate {
                backup_completed: Some(false),
                restore_completed: Some(false),
                restore_failed: Some(false),
                ..MailNotificationsUpdate::default()
            }),
            ..PanelSettingsUpdate::default()
        })
        .expect("valid update");
    panel
        .save_panel_settings(&next)
        .await
        .expect("panel settings saved");

    service
        .notify(
            recipient.id(),
            NotificationEvent::ManualBackupCompleted {
                server_id,
                server_name: server_name.clone(),
                backup: "alpha.tar".to_owned(),
            },
        )
        .await;
    service
        .notify(
            recipient.id(),
            NotificationEvent::RestoreCompleted {
                server_id,
                server_name: server_name.clone(),
            },
        )
        .await;
    service
        .notify(
            recipient.id(),
            NotificationEvent::RestoreFailed {
                server_id,
                server_name: server_name.clone(),
                reason: "disk full".to_owned(),
            },
        )
        .await;
    assert_eq!(mailer.messages(), Vec::new());

    service
        .notify(
            recipient.id(),
            NotificationEvent::SubuserAdded {
                server_id,
                server_name,
            },
        )
        .await;
    assert_eq!(mailer.messages().len(), 1);
}

#[tokio::test]
async fn system_template_mail_renders_edited_templates_with_variables() {
    let fixture = fixture();
    let recipient = user(&fixture, "owner@example.test", false).await;
    let cases = vec![
        (
            EmailTemplateKind::ServerCreated,
            vec![
                ("hostname", "web-1"),
                ("ip", "10.0.0.10"),
                ("name", "web-1"),
            ],
        ),
        (
            EmailTemplateKind::ServerSuspended,
            vec![
                ("hostname", "web-1"),
                ("ip", "10.0.0.10"),
                ("name", "web-1"),
            ],
        ),
        (
            EmailTemplateKind::ServerUnsuspended,
            vec![
                ("hostname", "web-1"),
                ("ip", "10.0.0.10"),
                ("name", "web-1"),
            ],
        ),
        (
            EmailTemplateKind::BandwidthOveruse,
            vec![
                ("hostname", "web-1"),
                ("ip", "10.0.0.10"),
                ("usage", "105%"),
            ],
        ),
        (
            EmailTemplateKind::AutoSuspendWarning,
            vec![("hostname", "web-1"), ("usage", "95%")],
        ),
        (
            EmailTemplateKind::AutoSuspended,
            vec![("hostname", "web-1"), ("usage", "95%")],
        ),
        (
            EmailTemplateKind::TaskFailure,
            vec![
                ("name", "install"),
                ("status", "failed"),
                ("error", "disk full"),
            ],
        ),
    ];

    for (kind, values) in &cases {
        let subject = format!("Edited {} subject", kind.as_str());
        let body = kind
            .variables()
            .iter()
            .map(|variable| format!("{variable}={{{{{variable}}}}}"))
            .collect::<Vec<_>>()
            .join(" ");
        let template = EmailTemplate::new(EmailTemplateId::new(), *kind, subject, body)
            .expect("valid template");
        fixture
            .templates
            .create(&template)
            .await
            .expect("template stored");
        let variables = values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        fixture
            .service
            .send_template(recipient.id(), *kind, variables)
            .await;
    }

    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), cases.len());
    for (message, (kind, values)) in messages.iter().zip(cases.iter()) {
        assert_eq!(message.to, "owner@example.test");
        assert_eq!(message.subject, format!("Edited {} subject", kind.as_str()));
        for (name, value) in values {
            assert!(
                message.body.contains(&format!("{name}={value}")),
                "{}: {}",
                kind.as_str(),
                message.body
            );
        }
        assert!(!message.body.contains("{{"), "{}", message.body);
    }
}
