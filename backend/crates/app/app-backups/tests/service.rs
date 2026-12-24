//! Restore: only a completed backup restores, the server enters restoring, and
//! the worker receives the archive through the job queue.

use std::sync::Arc;

use app_backups::{BackupCompletionReport, BackupService};
use async_trait::async_trait;
use domain_backups::fakes::{
    FakeHostResolver, InMemoryBackupHostRepository, InMemoryBackupPlanRepository,
    InMemoryBackupRepository, InMemoryBackupServerRepository, InMemoryBackupSettingsRepository,
    InMemoryPendingUploadRepository, InMemoryRestoreRepository,
};
use domain_backups::{
    Backup, BackupId, BackupRepository, BackupServerId, BackupStatus, BackupType,
    RestoreRepository as _,
};

use domain_nodes::fakes::FakeNodeGateway;
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, ReverseCipher};
use leaf_kernel::id::{NodeId, ServerId, UserId};
use leaf_kernel::transfer::TransferSigner;

fn server() -> Server {
    let spec = ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        NodeId::new(),
        "mine".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("running");

    server
}

struct Fixture {
    service: BackupService,
    backups: Arc<InMemoryBackupRepository>,
    restores: Arc<InMemoryRestoreRepository>,
    servers: Arc<InMemoryServerRepository>,
    jobs: Arc<FakeJobQueue>,
    tasks: Arc<domain_operations::fakes::InMemoryTaskRepository>,
    notifier: Arc<domain_notifications::fakes::RecordingNotifier>,
    activity: domain_audit::AuditContract,
}

fn test_signing() -> std::sync::Arc<pq_envelope::HybridSigningKey> {
    static KEY: std::sync::LazyLock<std::sync::Arc<pq_envelope::HybridSigningKey>> =
        std::sync::LazyLock::new(|| {
            std::sync::Arc::new(
                pq_envelope::IdentityKeypair::generate()
                    .expect("test panel identity")
                    .signing()
                    .clone(),
            )
        });
    std::sync::Arc::clone(&KEY)
}

fn fixture() -> Fixture {
    let backups = Arc::new(InMemoryBackupRepository::default());
    let restores = Arc::new(InMemoryRestoreRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let notifier = Arc::new(domain_notifications::fakes::RecordingNotifier::default());
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
        "2026-12-17T12:00:00Z".parse().expect("a valid instant"),
    ));
    let signer = Arc::new(TransferSigner::new(test_signing(), Arc::clone(&clock), 900));
    let activity = domain_audit::fakes::in_memory_contract();
    let service = BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        restores.clone(),
        servers.clone(),
        jobs.clone(),
        tasks.clone(),
        activity.sink.clone(),
        Arc::new(InMemoryBackupHostRepository::default()),
        Arc::new(InMemoryBackupSettingsRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(ReverseCipher),
        signer,
        clock,
        Arc::new(InMemoryPendingUploadRepository::default()),
    )
    .with_notifier(notifier.clone())
    .with_host_resolver(Arc::new(FakeHostResolver::default()));

    Fixture {
        service,
        backups,
        restores,
        servers,
        jobs,
        tasks,
        notifier,
        activity,
    }
}

fn backup(server: ServerId, completed: bool) -> Backup {
    let mut backup = Backup::new(
        BackupId::new(),
        server,
        None,
        BackupServerId::new(),
        BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    if completed {
        backup.mark_successful("/backups/a.tar".to_owned(), 1024);
    }

    backup
}

#[tokio::test]
async fn restoring_a_completed_backup_marks_the_server_and_queues_the_job() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskSubject, TaskType};
    let fixture = fixture();
    let server = server();
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), true);
    fixture.backups.create(&backup).await.expect("stored");

    fixture
        .service
        .restore(backup.id(), domain_audit::AuditContext::user(UserId::new()))
        .await
        .expect("the restore is accepted");

    let restoring = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(restoring.status(), ServerStatus::RestoringBackup);
    assert_eq!(
        fixture.jobs.enqueued(),
        vec![Job::Restore {
            server_id: server.id(),
            backup_id: Some(backup.id().as_uuid()),
            archive: "/backups/a.tar".to_owned(),
        }]
    );
    let stored = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup succeeds")
        .expect("the backup is present");
    assert_eq!(
        stored.status(),
        &domain_backups::BackupStatus::Successful,
        "the backup is marked restored only when the worker succeeds"
    );
    let tasks = fixture
        .tasks
        .list(&TaskFilter::default())
        .await
        .expect("tasks");
    assert_eq!(tasks.len(), 1, "the restore is recorded as a task");
    assert_eq!(tasks[0].task_type(), TaskType::Restore);
    assert_eq!(tasks[0].subject(), TaskSubject::Server(server.id()));
    assert_eq!(tasks[0].status(), TaskStatus::Queued);

    let restores = fixture
        .restores
        .list_by_server(server.id())
        .await
        .expect("restores list");
    assert_eq!(restores.len(), 1, "the restore lifecycle record exists");
    assert_eq!(restores[0].status(), domain_backups::RestoreStatus::Pending);
    assert_eq!(restores[0].backup_id(), Some(backup.id()));
}

#[tokio::test]
async fn restoring_an_incomplete_backup_is_a_conflict() {
    let fixture = fixture();
    let server = server();
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), false);
    fixture.backups.create(&backup).await.expect("stored");

    let error = fixture
        .service
        .restore(backup.id(), domain_audit::AuditContext::user(UserId::new()))
        .await
        .expect_err("a pending backup cannot be restored");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(fixture.jobs.enqueued(), Vec::<Job>::new());
    let unchanged = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(unchanged.status(), ServerStatus::Running);
}

#[tokio::test]
async fn completing_a_manual_backup_notifies_the_owner() {
    let fixture = fixture();
    let server = server();
    let ServerOwner::User(owner) = server.owner() else {
        panic!("the fixture server has a user owner");
    };
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), false);
    fixture.backups.create(&backup).await.expect("stored");

    fixture
        .service
        .complete_backup(
            backup.id(),
            "/backups/manual.tar".to_owned(),
            2048,
            domain_audit::AuditContext::user(UserId::new()),
        )
        .await
        .expect("completed");

    let events = fixture.notifier.delivered_to(owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::ManualBackupCompleted {
                server_id,
                server_name,
                backup,
            } if *server_id == server.id()
                && server_name == "mine"
                && backup == "/backups/manual.tar"
        )),
        "the owner receives the manual backup notification: {events:?}"
    );
}

#[tokio::test]
async fn completing_a_scheduled_backup_notifies_the_owner_as_scheduled() {
    let fixture = fixture();
    let server = server();
    let ServerOwner::User(owner) = server.owner() else {
        panic!("the fixture server has a user owner");
    };
    fixture.servers.create(&server).await.expect("stored");
    let mut scheduled = Backup::new(
        BackupId::new(),
        server.id(),
        Some(domain_backups::BackupPlanId::new()),
        BackupServerId::new(),
        BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    scheduled.mark_successful("/backups/nightly.tar".to_owned(), 1024);
    fixture.backups.create(&scheduled).await.expect("stored");

    fixture
        .service
        .complete_backup(
            scheduled.id(),
            "/backups/nightly.tar".to_owned(),
            4096,
            domain_audit::AuditContext::user(UserId::new()),
        )
        .await
        .expect("completed");

    let events = fixture.notifier.delivered_to(owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::ScheduledBackupCompleted {
                server_id,
                backup,
                ..
            } if *server_id == server.id() && backup == "/backups/nightly.tar"
        )),
        "the owner receives the scheduled backup notification: {events:?}"
    );
}

struct RefusingJobQueue;

#[async_trait]
impl JobQueue for RefusingJobQueue {
    async fn enqueue(&self, _job: Job) -> Result<(), DomainError> {
        Err(DomainError::unavailable("queue"))
    }
}

#[tokio::test]
async fn restore_enqueue_failure_notifies_the_owner_with_the_reason() {
    let backups = Arc::new(InMemoryBackupRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let notifier = Arc::new(domain_notifications::fakes::RecordingNotifier::default());
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
        "2026-12-17T12:00:00Z".parse().expect("a valid instant"),
    ));
    let signer = Arc::new(TransferSigner::new(test_signing(), Arc::clone(&clock), 900));
    let activity = domain_audit::fakes::in_memory_contract();
    let service = BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        Arc::new(InMemoryRestoreRepository::default()),
        servers.clone(),
        Arc::new(RefusingJobQueue),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        activity.sink.clone(),
        Arc::new(InMemoryBackupHostRepository::default()),
        Arc::new(InMemoryBackupSettingsRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(ReverseCipher),
        signer,
        clock,
        Arc::new(InMemoryPendingUploadRepository::default()),
    )
    .with_notifier(notifier.clone())
    .with_host_resolver(Arc::new(FakeHostResolver::default()));
    let server = server();
    let ServerOwner::User(owner) = server.owner() else {
        panic!("the fixture server has a user owner");
    };
    servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), true);
    backups.create(&backup).await.expect("stored");

    service
        .restore(backup.id(), domain_audit::AuditContext::user(UserId::new()))
        .await
        .expect_err("the queue refuses the restore job");

    let events = notifier.delivered_to(owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::RestoreFailed {
                server_id,
                reason,
                ..
            } if *server_id == server.id() && reason.contains("queue")
        )),
        "the owner receives the restore failure notification: {events:?}"
    );
}

#[tokio::test]
async fn reporting_completion_notifies_the_owner() {
    let fixture = fixture();
    let server = server();
    let ServerOwner::User(owner) = server.owner() else {
        panic!("the fixture server has a user owner");
    };
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), false);
    fixture.backups.create(&backup).await.expect("stored");

    let completed = fixture
        .service
        .report_completion(
            backup.id(),
            BackupCompletionReport {
                success: true,
                size_bytes: 4096,
                checksum: "sha1:abc".to_owned(),
                location: "/backups/nightly.tar".to_owned(),
                completed_at: None,
                reason: None,
            },
        )
        .await
        .expect("the completion is recorded");
    assert_eq!(completed.status(), &BackupStatus::Successful);

    let events = fixture.notifier.delivered_to(owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::ManualBackupCompleted {
                server_id,
                backup,
                ..
            } if *server_id == server.id() && backup == "/backups/nightly.tar"
        )),
        "the owner receives the completion notification: {events:?}"
    );
}

#[tokio::test]
async fn legacy_backup_completion_records_activity_with_actor_and_subject() {
    let fixture = fixture();
    let owner = UserId::new();
    let server_record = server();
    fixture
        .servers
        .create(&server_record)
        .await
        .expect("stored");
    let backup = Backup::new(
        BackupId::new(),
        server_record.id(),
        None,
        BackupServerId::new(),
        BackupType::Full,
        Some(owner),
        jiff::Timestamp::now(),
    );
    fixture.backups.create(&backup).await.expect("stored");

    fixture
        .service
        .complete_backup(
            backup.id(),
            "/backups/a.tar".to_owned(),
            42,
            domain_audit::AuditContext::user(owner),
        )
        .await
        .expect("completed");

    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerBackupComplete),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("listed");
    let record = page.entries().first().expect("completion recorded");
    assert_eq!(
        record.actor().and_then(domain_audit::Actor::user_id),
        Some(owner)
    );
    assert_eq!(
        record.subjects(),
        &[domain_audit::AuditSubject::server(server_record.id(), None)]
    );
}
