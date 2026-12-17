//! Restore: only a completed backup restores, the server enters restoring, and
//! the worker receives the archive through the job queue.

use std::sync::Arc;

use app_backups::BackupService;
use domain_backups::fakes::{
    InMemoryBackupPlanRepository, InMemoryBackupRepository, InMemoryBackupServerRepository,
};
use domain_backups::{Backup, BackupId, BackupRepository, BackupServerId, BackupType};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::job::Job;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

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
    servers: Arc<InMemoryServerRepository>,
    jobs: Arc<FakeJobQueue>,
    tasks: Arc<domain_operations::fakes::InMemoryTaskRepository>,
}

fn fixture() -> Fixture {
    let backups = Arc::new(InMemoryBackupRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let service = BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        servers.clone(),
        jobs.clone(),
        tasks.clone(),
    );

    Fixture {
        service,
        backups,
        servers,
        jobs,
        tasks,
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
        .restore(backup.id())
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
        .restore(backup.id())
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
