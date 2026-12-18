//! Operational system messages: CPU auto-suspend templates and task failures.

use std::sync::Arc;

use app_notifications::NotificationService;
use app_operations::OperationsService;
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings,
};
use domain_operations::fakes::{
    InMemoryAuditLogRepository, InMemoryMonitoringRepository, InMemoryTaskRepository,
};
use domain_operations::{CpuAutoSuspendPolicy, TaskSubject, TaskType};
use domain_platform::ports::InMemoryEmailTemplateRepository;
use domain_platform::{
    EmailTemplate, EmailTemplateId, EmailTemplateKind, EmailTemplateRepository as _,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{PasswordHash, User, UserRepository as _};
use leaf_kernel::fakes::RecordingMailer;
use leaf_kernel::id::{NodeId, ServerId, UserId};

fn server(owner: UserId, name: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        NodeId::new(),
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.mark_running().expect("the server runs");
    server
}

async fn owner(users: &InMemoryUserRepository, email: &str) -> User {
    let mut user = User::new(
        UserId::new(),
        email.parse().expect("a valid email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid hash"),
        false,
    );
    user.verify_email();
    users.create(&user).await.expect("user stored");
    user
}

async fn template(
    templates: &InMemoryEmailTemplateRepository,
    kind: EmailTemplateKind,
    subject: &str,
    body: &str,
) {
    let template = EmailTemplate::new(
        EmailTemplateId::new(),
        kind,
        subject.to_owned(),
        body.to_owned(),
    )
    .expect("valid template");
    templates.create(&template).await.expect("template stored");
}

#[tokio::test]
async fn auto_suspend_warning_and_suspension_render_edited_templates() {
    let users = Arc::new(InMemoryUserRepository::default());
    let recipient = owner(&users, "owner@example.test").await;
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    template(
        &templates,
        EmailTemplateKind::AutoSuspendWarning,
        "Warning {{hostname}} {{usage}}",
        "CPU on {{hostname}} reached {{usage}}",
    )
    .await;
    template(
        &templates,
        EmailTemplateKind::AutoSuspended,
        "Suspended {{hostname}}",
        "{{hostname}} suspended at {{usage}}",
    )
    .await;
    let mailer = Arc::new(RecordingMailer::default());
    let notifications = Arc::new(NotificationService::new(
        users,
        Arc::new(InMemoryNotificationPreferenceRepository::default()),
        Arc::new(InMemoryNotificationSettings::default()),
        mailer.clone(),
        templates,
    ));
    let servers = Arc::new(InMemoryServerRepository::default());
    let mut record = server(recipient.id(), "web");
    record
        .set_hostname("web.example.test".to_owned())
        .expect("valid hostname");
    servers.create(&record).await.expect("server stored");
    let service = OperationsService::new(
        Arc::new(InMemoryTaskRepository::default()),
        Arc::new(InMemoryAuditLogRepository::default()),
        Arc::new(InMemoryMonitoringRepository::default()),
        servers,
    )
    .with_template_mailer(notifications);
    let policy = CpuAutoSuspendPolicy::new(true, 90, 5).expect("valid policy");
    let now = "2026-12-15T10:00:00Z".parse().expect("a valid instant");

    service
        .record_server_sample(record.id(), "cpu".to_owned(), 95.0, &policy, 2, now)
        .await
        .expect("warning sample recorded");
    service
        .record_server_sample(record.id(), "cpu".to_owned(), 95.0, &policy, 10, now)
        .await
        .expect("suspending sample recorded");

    let messages = mailer.messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].to, "owner@example.test");
    assert_eq!(messages[0].subject, "Warning web.example.test 95%");
    assert_eq!(messages[0].body, "CPU on web.example.test reached 95%");
    assert_eq!(messages[1].subject, "Suspended web.example.test");
    assert_eq!(messages[1].body, "web.example.test suspended at 95%");
}

#[tokio::test]
async fn task_failure_renders_the_edited_template_with_variables() {
    let users = Arc::new(InMemoryUserRepository::default());
    let actor = owner(&users, "admin@example.test").await;
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    template(
        &templates,
        EmailTemplateKind::TaskFailure,
        "Task {{name}} {{status}}",
        "{{name}} failed: {{error}}",
    )
    .await;
    let mailer = Arc::new(RecordingMailer::default());
    let notifications = Arc::new(NotificationService::new(
        users,
        Arc::new(InMemoryNotificationPreferenceRepository::default()),
        Arc::new(InMemoryNotificationSettings::default()),
        mailer.clone(),
        templates,
    ));
    let service = OperationsService::new(
        Arc::new(InMemoryTaskRepository::default()),
        Arc::new(InMemoryAuditLogRepository::default()),
        Arc::new(InMemoryMonitoringRepository::default()),
        Arc::new(InMemoryServerRepository::default()),
    )
    .with_template_mailer(notifications);
    let now = "2026-12-15T10:00:00Z".parse().expect("a valid instant");
    let task = service
        .queue_task(
            TaskType::Install,
            TaskSubject::Server(ServerId::new()),
            Some(actor.id()),
            now,
        )
        .await
        .expect("task queued");
    service
        .start_task(task.id(), now)
        .await
        .expect("task started");
    service
        .fail_task(task.id(), "disk full".to_owned(), now)
        .await
        .expect("task failed");

    let messages = mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "admin@example.test");
    assert_eq!(messages[0].subject, "Task install failed");
    assert_eq!(messages[0].body, "install failed: disk full");
}
