//! Backup hosts and the hosted backup lifecycle: selection, limits, throttles,
//! serialization, completion, locking, download, deletion, restore, and
//! keep-backups.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use support::RecordingBackupTunnel;

use app_backups::{
    BackupActor, BackupCompletionReport, BackupHostChanges, BackupService, NewBackupHost,
    NewBackupPlan, NewBackupServer, NewHostedBackup,
};
use domain_backups::fakes::{
    FakeHostResolver, InMemoryBackupHostRepository, InMemoryBackupPlanRepository,
    InMemoryBackupRepository, InMemoryBackupServerRepository, InMemoryBackupSettingsRepository,
    InMemoryPendingUploadRepository, InMemoryRestoreRepository, RecordingBackupStorageAccess,
};
use domain_backups::{
    Backup, BackupHost, BackupId, BackupPriority, BackupRepository as _, BackupScheme,
    BackupServerKind, BackupSettings, BackupStatus, BackupThrottle, BackupType, RestoreId,
    RestoreRepository as _,
};
use domain_extensions::ExtensionPointRegistry;
use domain_nodes::fakes::FakeNodeGateway;
use domain_notifications::NotificationEvent;
use domain_notifications::fakes::RecordingNotifier;
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::{
    FeatureLimits, Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec, ServerStatus,
};
use domain_settings::fakes::InMemorySettingsRepository;
use domain_settings::{PanelSettingsUpdate, SettingsRepository as _};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, ReverseCipher};
use leaf_kernel::id::{EggId, NodeId, ServerId, UserId};
use leaf_kernel::transfer::{TransferAction, TransferGrant, TransferSigner};

struct Fixture {
    service: BackupService,
    backups: Arc<InMemoryBackupRepository>,
    restores: Arc<InMemoryRestoreRepository>,
    servers: Arc<InMemoryServerRepository>,
    hosts: Arc<InMemoryBackupHostRepository>,
    settings: Arc<InMemoryBackupSettingsRepository>,
    panel_settings: Arc<InMemorySettingsRepository>,
    pending_uploads: Arc<InMemoryPendingUploadRepository>,
    archive_transport: Arc<RecordingBackupStorageAccess>,
    tunnel: Arc<RecordingBackupTunnel>,
    gateway: Arc<FakeNodeGateway>,
    activity: domain_audit::AuditContract,
    clock: Arc<FixedClock>,
    notifier: Arc<RecordingNotifier>,
    jobs: Arc<FakeJobQueue>,
    tasks: Arc<domain_operations::fakes::InMemoryTaskRepository>,
    extensions: Arc<ExtensionPointRegistry>,
    resolver: Arc<FakeHostResolver>,
    node: NodeId,
    owner: UserId,
}

fn fixture_with(gateway: FakeNodeGateway, node: NodeId) -> Fixture {
    let backups = Arc::new(InMemoryBackupRepository::default());
    let restores = Arc::new(InMemoryRestoreRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let hosts = Arc::new(InMemoryBackupHostRepository::default());
    let settings = Arc::new(InMemoryBackupSettingsRepository::default());
    let panel_settings = Arc::new(InMemorySettingsRepository::default());
    let pending_uploads = Arc::new(InMemoryPendingUploadRepository::default());
    let archive_transport = Arc::new(RecordingBackupStorageAccess::default());
    let gateway = Arc::new(gateway);
    let clock = Arc::new(FixedClock::new(
        "2026-12-17T12:00:00Z".parse().expect("a valid instant"),
    ));
    let clock_dyn: Arc<dyn Clock> = clock.clone();
    let signer = Arc::new(TransferSigner::new(
        b"test-backup-secret".to_vec(),
        Arc::clone(&clock_dyn),
        900,
    ));
    let activity = domain_audit::fakes::in_memory_contract();
    let notifier = Arc::new(RecordingNotifier::default());
    let extensions = Arc::new(ExtensionPointRegistry::new());
    let resolver = Arc::new(FakeHostResolver::default());
    let tunnel = Arc::new(RecordingBackupTunnel::new(gateway.clone()));
    let service = BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        restores.clone(),
        servers.clone(),
        jobs.clone(),
        tasks.clone(),
        activity.sink.clone(),
        hosts.clone(),
        settings.clone(),
        gateway.clone(),
        Arc::new(ReverseCipher),
        signer,
        clock_dyn,
        pending_uploads.clone(),
    )
    .with_backup_storage_access(archive_transport.clone())
    .with_backup_tunnel(tunnel.clone())
    .with_notifier(notifier.clone())
    .with_extension_points(Arc::clone(&extensions))
    .with_host_resolver(resolver.clone())
    .with_panel_settings(panel_settings.clone());
    Fixture {
        service,
        jobs,
        tasks,
        backups,
        restores,
        servers,
        hosts,
        settings,
        panel_settings,
        pending_uploads,
        archive_transport,
        tunnel,
        gateway,
        activity,
        clock,
        notifier,
        extensions,
        resolver,
        node,
        owner: UserId::new(),
    }
}

/// Build a fresh service over the same repositories, as a panel restart would.
fn restarted_service(fixture: &Fixture) -> BackupService {
    let clock: Arc<dyn Clock> = fixture.clock.clone();
    let signer = Arc::new(TransferSigner::new(
        b"test-backup-secret".to_vec(),
        Arc::clone(&clock),
        900,
    ));
    let activity = domain_audit::fakes::in_memory_contract();
    BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        fixture.backups.clone(),
        Arc::new(InMemoryRestoreRepository::default()),
        fixture.servers.clone(),
        Arc::new(FakeJobQueue::default()),
        fixture.tasks.clone(),
        activity.sink.clone(),
        fixture.hosts.clone(),
        fixture.settings.clone(),
        fixture.gateway.clone(),
        Arc::new(ReverseCipher),
        signer,
        clock,
        fixture.pending_uploads.clone(),
    )
    .with_backup_storage_access(fixture.archive_transport.clone())
    .with_panel_settings(fixture.panel_settings.clone())
}

async fn run_jobs(fixture: &Fixture) {
    for job in fixture.jobs.take() {
        match job {
            domain_servers::job::Job::Backup { backup_id } => fixture
                .service
                .run_backup(BackupId::from_uuid(backup_id))
                .await
                .expect("the backup job runs"),
            domain_servers::job::Job::RestoreHosted { restore_id, actor } => fixture
                .service
                .run_hosted_restore(RestoreId::from_uuid(restore_id), actor)
                .await
                .expect("the restore job runs"),
            other => panic!("unexpected job {other:?}"),
        }
    }
}

fn fixture() -> Fixture {
    let node = NodeId::new();
    fixture_with(FakeNodeGateway::answering_for(node), node)
}

fn admin() -> BackupActor {
    BackupActor {
        user_id: UserId::new(),
        is_admin: true,
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    }
}

fn owner_actor(fixture: &Fixture) -> BackupActor {
    BackupActor {
        user_id: fixture.owner,
        is_admin: false,
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    }
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

async fn store_server(fixture: &Fixture, limit: u32) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(fixture.owner),
        fixture.node,
        "web".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("running");
    server.set_feature_limits(FeatureLimits::new(0, 0, limit));
    fixture.servers.create(&server).await.expect("stored");
    server
}

fn configuration() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("bucket".to_owned(), "leaf-backups".to_owned()),
        ("endpoint".to_owned(), "s3.example.com".to_owned()),
        ("secret_key".to_owned(), "shh".to_owned()),
    ])
}

async fn create_host(fixture: &Fixture, nodes: Vec<NodeId>) -> BackupHost {
    fixture
        .service
        .create_host(
            &admin(),
            NewBackupHost {
                name: "offsite".to_owned(),
                schema: "s3".to_owned(),
                configuration: configuration(),
                nodes,
            },
        )
        .await
        .expect("the host is created")
}

async fn create_destination(fixture: &Fixture) -> domain_backups::BackupServer {
    fixture
        .service
        .create_destination(
            admin().user_id,
            None,
            NewBackupServer {
                name: "local".to_owned(),
                kind: BackupServerKind::Local,
                bucket: String::new(),
                directory: "/backups".to_owned(),
                endpoint: None,
                credentials: None,
                nodes: vec![fixture.node],
            },
        )
        .await
        .expect("the destination is created")
}

fn request() -> NewHostedBackup {
    NewHostedBackup {
        name: "nightly".to_owned(),
        ignored_files: vec!["*.log".to_owned()],
        lock: false,
        include_configuration: false,
    }
}

async fn seed_successful_backup(fixture: &Fixture, server: &Server, host: &BackupHost) -> Backup {
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "seeded".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    backup.set_server_name(server.name().to_owned());
    backup.set_server_owner(Some(fixture.owner));
    backup.complete_success(
        "/backups/seeded.tar.gz".to_owned(),
        2048,
        "checksum".to_owned(),
        fixture.clock.now(),
    );
    fixture.backups.create(&backup).await.expect("stored");
    backup
}

#[tokio::test]
async fn host_associated_with_node_is_used_and_its_secret_is_hidden() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;

    let ciphertext = host.configuration_ciphertext();
    assert!(!ciphertext.contains("bucket"), "configuration is encrypted");
    assert!(!ciphertext.contains("shh"), "secret is encrypted");
    let revealed = fixture
        .service
        .reveal_configuration(&host)
        .expect("reveals");
    assert_eq!(
        revealed.get("bucket").map(String::as_str),
        Some("leaf-backups")
    );
    assert!(!revealed.contains_key("secret_key"));

    let pending = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the backup is queued");
    assert_eq!(pending.status(), &BackupStatus::Pending);
    run_jobs(&fixture).await;
    let backup = fixture
        .backups
        .find_by_id(pending.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(backup.status(), &BackupStatus::Successful);
    assert_eq!(backup.host_id(), Some(host.id()));
    assert_eq!(backup.name(), "nightly");
    assert_eq!(backup.ignored_files(), vec!["*.log".to_owned()].as_slice());
    assert_eq!(backup.checksum(), Some("fake-checksum"));
    assert!(backup.size_bytes() >= 1024);
    assert!(backup.completed_at().is_some());
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("create_backup fake-container")),
        "the node received the backup request"
    );
}

#[tokio::test]
async fn global_host_is_a_fallback_only_with_random_selection() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, Vec::new()).await;

    let refused = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect_err("random selection is disabled");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");

    fixture
        .service
        .save_backup_settings(&admin(), BackupSettings::new(true, None))
        .await
        .expect("settings saved");

    let backup = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the global host serves the node");
    assert_eq!(backup.host_id(), Some(host.id()));
}

#[tokio::test]
async fn no_host_available_is_a_conflict() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    fixture
        .service
        .save_backup_settings(&admin(), BackupSettings::new(true, None))
        .await
        .expect("settings saved");

    let error = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect_err("no host exists");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn node_failure_marks_the_backup_failed_unlocked_and_empty() {
    let node = NodeId::new();
    let fixture = fixture_with(FakeNodeGateway::refusing(node, "disk full"), node);
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![node]).await;

    let mut locked = request();
    locked.lock = true;
    let pending = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), locked, false)
        .await
        .expect("the backup is queued");
    run_jobs(&fixture).await;
    let backup = fixture
        .backups
        .find_by_id(pending.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(backup.host_id(), Some(host.id()));
    assert!(
        matches!(backup.status(), BackupStatus::Failed(_)),
        "{:?}",
        backup.status()
    );
    assert!(!backup.is_locked());
    assert_eq!(backup.size_bytes(), 0);
}

#[tokio::test]
async fn backup_limit_and_zero_limit_are_conflicts() {
    let fixture = fixture();
    let server = store_server(&fixture, 1).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;

    fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the first backup fits the limit");
    let error = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect_err("the limit is reached");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let zero = store_server(&fixture, 0).await;
    let error = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), zero.id(), request(), false)
        .await
        .expect_err("a zero limit refuses backups");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn concurrent_creates_are_serialized_per_server() {
    let fixture = fixture();
    let server = store_server(&fixture, 1).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let actor = owner_actor(&fixture);

    let (first, second) = tokio::join!(
        fixture
            .service
            .create_hosted_backup(&actor, server.id(), request(), false),
        fixture
            .service
            .create_hosted_backup(&actor, server.id(), request(), false),
    );
    let accepted = [first, second].into_iter().flatten().count();
    assert_eq!(accepted, 1, "exactly one create wins the limit");
    assert_eq!(
        fixture
            .backups
            .list_by_server(server.id())
            .await
            .expect("lists")
            .len(),
        1
    );
}

#[tokio::test]
async fn configured_throttle_limits_creates_and_recovers() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    fixture
        .service
        .save_backup_settings(
            &admin(),
            BackupSettings::new(false, Some(BackupThrottle::new(1, 60).expect("valid"))),
        )
        .await
        .expect("settings saved");

    fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("first create fits");
    let throttled = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect_err("second create is throttled");
    assert!(
        matches!(throttled, DomainError::RateLimited { .. }),
        "{throttled}"
    );

    fixture.clock.advance(61);
    fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the window recovers");
}

#[tokio::test]
async fn completion_is_recorded_once_and_duplicates_are_rejected() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "pending".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    fixture.backups.create(&backup).await.expect("stored");

    let completed_at: jiff::Timestamp = "2026-12-17T12:05:00Z".parse().expect("valid");
    let completed = fixture
        .service
        .report_completion(
            backup.id(),
            BackupCompletionReport {
                success: true,
                size_bytes: 4096,
                checksum: "sha256:abc".to_owned(),
                location: "/backups/pending.tar.gz".to_owned(),
                completed_at: Some(completed_at),
                reason: None,
            },
        )
        .await
        .expect("the report is accepted");
    assert_eq!(completed.status(), &BackupStatus::Successful);
    assert_eq!(completed.size_bytes(), 4096);
    assert_eq!(completed.checksum(), Some("sha256:abc"));
    assert_eq!(completed.completed_at(), Some(completed_at));

    let duplicate = fixture
        .service
        .report_completion(
            backup.id(),
            BackupCompletionReport {
                success: true,
                size_bytes: 1,
                checksum: "other".to_owned(),
                location: "/backups/other.tar.gz".to_owned(),
                completed_at: None,
                reason: None,
            },
        )
        .await
        .expect_err("a second report is rejected");
    assert!(matches!(duplicate, DomainError::Conflict(_)), "{duplicate}");
}

#[tokio::test]
async fn rename_lock_and_delete_rules_and_events() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;
    let actor = owner_actor(&fixture);

    let renamed = fixture
        .service
        .rename_backup(&actor, backup.id(), "renamed".to_owned())
        .await
        .expect("renamed");
    assert_eq!(renamed.name(), "renamed");

    let locked = fixture
        .service
        .set_backup_lock(&actor, backup.id(), true)
        .await
        .expect("locked");
    assert!(locked.is_locked());

    let refused = fixture
        .service
        .delete_backup(&actor, backup.id())
        .await
        .expect_err("a locked successful backup is not deletable");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");

    let unlocked = fixture
        .service
        .set_backup_lock(&actor, backup.id(), false)
        .await
        .expect("unlocked");
    assert!(!unlocked.is_locked());

    fixture
        .service
        .delete_backup(&actor, backup.id())
        .await
        .expect("unlocked backup deletes");
    assert!(
        fixture
            .backups
            .find_by_id(backup.id())
            .await
            .expect("lookup")
            .is_none()
    );

    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery::default(),
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let events: Vec<&str> = page
        .entries()
        .iter()
        .map(|record| record.event().as_str())
        .collect();
    for expected in [
        "server:backup.rename",
        "server:backup.lock",
        "server:backup.unlock",
        "server:backup.delete",
    ] {
        assert!(
            events.contains(&expected),
            "missing {expected} in {events:?}"
        );
    }
}

#[tokio::test]
async fn failed_backup_is_always_deletable() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "failed".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("valid");
    backup.set_server_owner(Some(fixture.owner));
    backup.mark_failed("disk full");
    backup.set_locked(true);
    fixture.backups.create(&backup).await.expect("stored");

    fixture
        .service
        .delete_backup(&owner_actor(&fixture), backup.id())
        .await
        .expect("a failed backup deletes even when locked");
}

#[tokio::test]
async fn download_link_serves_the_archive_and_expires() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;
    fixture
        .gateway
        .set_backup_archive(b"archive-bytes".to_vec());
    set_backup_checksum(&fixture, backup.id(), 13, &hex_sha256(b"archive-bytes")).await;

    let link = fixture
        .service
        .download_link(&owner_actor(&fixture), backup.id())
        .await
        .expect("link minted");
    assert!(link.url.starts_with("/api/v1/signed/backups/"));
    let token = link
        .url
        .strip_prefix("/api/v1/signed/backups/")
        .expect("a token");
    let downloaded = fixture
        .service
        .download_archive(token)
        .await
        .expect("downloads");
    assert_eq!(downloaded, b"archive-bytes");

    let expired = TransferGrant::new(
        server.id(),
        backup.id().to_string(),
        "/backups/seeded.tar.gz".to_owned(),
        TransferAction::Download,
        0,
    )
    .expect("valid grant")
    .mint(b"test-backup-secret")
    .expect("minted");
    let refused = fixture
        .service
        .download_archive(&expired)
        .await
        .expect_err("an expired token is refused");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");

    let wrong_action = TransferGrant::new(
        server.id(),
        backup.id().to_string(),
        "/backups/seeded.tar.gz".to_owned(),
        TransferAction::Upload,
        fixture.clock.now().as_second() + 100,
    )
    .expect("valid grant")
    .mint(b"test-backup-secret")
    .expect("minted");
    let refused = fixture
        .service
        .download_archive(&wrong_action)
        .await
        .expect_err("a wrong-action token is refused");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
}

#[tokio::test]
async fn restore_sets_restoring_and_records_the_outcome() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    let pending = fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), true)
        .await
        .expect("the restore is queued");
    assert_eq!(pending.id(), backup.id());
    let restoring = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restoring.status(), ServerStatus::RestoringBackup);
    run_jobs(&fixture).await;
    let restored = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restored.status(), &BackupStatus::Restored);
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        fixture.gateway.calls().iter().any(
            |call| call.contains("restore_backup_from_store") && call.contains("truncate=true")
        ),
        "the node received the restore with truncate"
    );
}

#[tokio::test]
async fn restore_failure_returns_the_server_to_normal() {
    let node = NodeId::new();
    let fixture = fixture_with(FakeNodeGateway::refusing(node, "archive corrupt"), node);
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), false)
        .await
        .expect("the restore is queued");
    run_jobs(&fixture).await;
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert_eq!(stored.error_reason(), Some("archive corrupt unavailable"));
    let stored_backup = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored_backup.status(), &BackupStatus::Successful);
}

#[tokio::test]
async fn restore_completion_notifies_the_owner() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), true)
        .await
        .expect("the restore is queued");
    run_jobs(&fixture).await;
    let events = fixture.notifier.delivered_to(fixture.owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::RestoreCompleted {
                server_id,
                server_name,
            } if *server_id == server.id() && server_name == "web"
        )),
        "the owner receives the restore completion notification: {events:?}"
    );
}

#[tokio::test]
async fn restore_failure_notifies_the_owner_with_the_reason() {
    let node = NodeId::new();
    let fixture = fixture_with(FakeNodeGateway::refusing(node, "archive corrupt"), node);
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), false)
        .await
        .expect("the restore is queued");
    run_jobs(&fixture).await;
    let events = fixture.notifier.delivered_to(fixture.owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::RestoreFailed {
                server_id,
                server_name,
                reason,
            } if *server_id == server.id()
                && server_name == "web"
                && reason.contains("archive corrupt")
        )),
        "the owner receives the restore failure notification: {events:?}"
    );
}

#[tokio::test]
async fn restore_is_refused_while_busy_or_uninstalled() {
    let fixture = fixture();
    let host = create_host(&fixture, vec![fixture.node]).await;

    let mut restoring = store_server(&fixture, 5).await;
    restoring.begin_restore().expect("restoring");
    fixture.servers.update(&restoring).await.expect("stored");
    let backup = seed_successful_backup(&fixture, &restoring, &host).await;
    let error = fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), false)
        .await
        .expect_err("already restoring");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut suspended = store_server(&fixture, 5).await;
    suspended.suspend().expect("suspended");
    fixture.servers.update(&suspended).await.expect("stored");
    let backup = seed_successful_backup(&fixture, &suspended, &host).await;
    let error = fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), false)
        .await
        .expect_err("suspended");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut uninstalled = store_server(&fixture, 5).await;
    uninstalled.set_installed(false, fixture.clock.now());
    fixture.servers.update(&uninstalled).await.expect("stored");
    let backup = seed_successful_backup(&fixture, &uninstalled, &host).await;
    let error = fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), false)
        .await
        .expect_err("not installed");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn keep_backups_marks_successful_backups_orphaned_and_names_the_server() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let successful = seed_successful_backup(&fixture, &server, &host).await;
    let mut failed = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "failed".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("valid");
    failed.set_server_name(server.name().to_owned());
    failed.set_server_owner(Some(fixture.owner));
    failed.mark_failed("disk full");
    fixture.backups.create(&failed).await.expect("stored");

    let removed = fixture
        .service
        .delete_for_server(server.id(), true, None)
        .await
        .expect("deletion runs");
    assert_eq!(removed, 1, "only the failed backup is removed");
    fixture
        .servers
        .delete(server.id())
        .await
        .expect("server gone");

    let orphaned = fixture
        .service
        .orphaned_backups(&owner_actor(&fixture))
        .await
        .expect("lists");
    assert_eq!(orphaned.len(), 1);
    assert_eq!(orphaned[0].id(), successful.id());
    assert!(orphaned[0].is_orphaned());
    assert_eq!(orphaned[0].server_name(), Some("web"));

    let mut second = store_server(&fixture, 5).await;
    let second_backup = seed_successful_backup(&fixture, &second, &host).await;
    second.rename("other".to_owned()).expect("renamed");
    fixture.servers.update(&second).await.expect("updated");
    let removed = fixture
        .service
        .delete_for_server(second.id(), false, None)
        .await
        .expect("deletion runs");
    assert_eq!(removed, 1);
    assert!(
        fixture
            .backups
            .find_by_id(second_backup.id())
            .await
            .expect("lookup")
            .is_none()
    );
}

#[tokio::test]
async fn restricted_admin_only_associates_accessible_nodes() {
    let fixture = fixture();
    let allowed = fixture.node;
    let forbidden = NodeId::new();
    let restricted = BackupActor {
        user_id: UserId::new(),
        is_admin: true,
        allowed_nodes: Some(BTreeSet::from([allowed])),
        server_access: None,
        access_token: None,
    };

    let error = fixture
        .service
        .create_host(
            &restricted,
            NewBackupHost {
                name: "outside".to_owned(),
                schema: "s3".to_owned(),
                configuration: configuration(),
                nodes: vec![forbidden],
            },
        )
        .await
        .expect_err("an inaccessible node is refused");
    assert!(matches!(error, DomainError::Forbidden), "{error}");

    let host = fixture
        .service
        .create_host(
            &restricted,
            NewBackupHost {
                name: "inside".to_owned(),
                schema: "node_local".to_owned(),
                configuration: BTreeMap::new(),
                nodes: vec![allowed],
            },
        )
        .await
        .expect("an accessible node is accepted");
    assert_eq!(host.nodes(), &BTreeSet::from([allowed]));

    let visible = fixture
        .service
        .list_hosts(&restricted)
        .await
        .expect("lists");
    assert_eq!(visible.len(), 1);
}

#[tokio::test]
async fn configuration_included_stores_the_server_document() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let mut with_config = request();
    with_config.include_configuration = true;
    let backup = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), with_config, false)
        .await
        .expect("backup runs");
    assert!(backup.include_configuration());
    let document = backup.configuration().expect("the configuration is stored");
    assert_eq!(document["name"], "web");
    assert_eq!(document["kind"], "container");

    let plain = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("backup runs");
    assert!(!plain.include_configuration());
    assert!(plain.configuration().is_none());
}

#[tokio::test]
async fn scheduled_backup_is_marked_and_host_changes_reencrypt() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), true)
        .await
        .expect("backup runs");
    assert!(backup.is_scheduled());

    let updated = fixture
        .service
        .update_host(
            &admin(),
            host.id(),
            BackupHostChanges {
                configuration: Some(BTreeMap::from([(
                    "bucket".to_owned(),
                    "other-bucket".to_owned(),
                )])),
                ..BackupHostChanges::default()
            },
        )
        .await
        .expect("host updated");
    assert_ne!(
        updated.configuration_ciphertext(),
        host.configuration_ciphertext()
    );
    let revealed = fixture
        .service
        .reveal_configuration(&updated)
        .expect("reveals");
    assert_eq!(
        revealed.get("bucket").map(String::as_str),
        Some("other-bucket")
    );
}

#[tokio::test]
async fn completing_logs_a_backup_complete_event() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("backup is queued");
    run_jobs(&fixture).await;

    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerBackupComplete),
            server_id: Some(server.id()),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    assert!(
        !page.entries().is_empty(),
        "the completion event is recorded"
    );
}

#[tokio::test]
async fn legacy_backup_defaults_stay_intact() {
    let backup = Backup::new(
        BackupId::new(),
        ServerId::new(),
        None,
        domain_backups::BackupServerId::new(),
        BackupType::Full,
        None,
        "2026-12-17T12:00:00Z".parse().expect("valid"),
    );
    assert_eq!(backup.status(), &BackupStatus::Pending);
    assert!(backup.destination_id().is_some());
    assert!(backup.host_id().is_none());
}

#[tokio::test]
async fn scheduled_backup_runs_without_a_user_actor() {
    use domain_backups::ScheduledBackup as _;

    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;

    fixture
        .service
        .run_scheduled_backup(server.id())
        .await
        .expect("the scheduled backup is queued");
    run_jobs(&fixture).await;

    let history = fixture
        .service
        .server_history(server.id())
        .await
        .expect("history lists");
    assert_eq!(history.len(), 1);
    assert!(history[0].is_scheduled());
    assert_eq!(history[0].host_id(), Some(host.id()));
    assert_eq!(history[0].created_by(), None);
    assert_eq!(history[0].status(), &BackupStatus::Successful);
}
#[tokio::test]
async fn configuration_included_keeps_startup_resources_and_egg_values() {
    let fixture = fixture();
    let mut server = store_server(&fixture, 5).await;
    let egg = EggId::new();
    server.set_egg_id(Some(egg));
    server.set_startup(Some("java -jar server.jar".to_owned()));
    server.set_egg_variables(BTreeMap::from([("MEMORY".to_owned(), "1G".to_owned())]));
    server.set_feature_limits(domain_servers::FeatureLimits::new(1, 2, 5));
    fixture.servers.update(&server).await.expect("updated");
    let _host = create_host(&fixture, vec![fixture.node]).await;

    let mut with_config = request();
    with_config.include_configuration = true;
    let backup = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), with_config, false)
        .await
        .expect("backup runs");
    let document = backup.configuration().expect("the configuration is stored");
    assert_eq!(document["kind"], "container");
    assert_eq!(document["cores"], 2);
    assert_eq!(document["memory_mb"], 1024);
    assert_eq!(document["disk_gb"], 10);
    assert_eq!(document["startup"], "java -jar server.jar");
    assert_eq!(document["egg_id"], egg.to_string());
    assert_eq!(document["egg_variables"]["MEMORY"], "1G");
    assert_eq!(document["feature_limits"]["backups"], 5);
}

#[tokio::test]
async fn export_configuration_requires_an_administrator() {
    let fixture = fixture();
    let mut server = store_server(&fixture, 5).await;
    let egg = EggId::new();
    server.set_egg_id(Some(egg));
    server.set_startup(Some("start".to_owned()));
    fixture.servers.update(&server).await.expect("updated");

    let exported = fixture
        .service
        .export_configuration(&admin(), server.id())
        .await
        .expect("the administrator exports the configuration");
    assert_eq!(exported.name(), "web");
    assert_eq!(exported.kind(), ServerKind::Container);
    assert_eq!(exported.spec().cores(), 2);
    assert_eq!(exported.spec().memory_mb(), 1024);
    assert_eq!(exported.startup(), Some("start"));
    assert_eq!(exported.egg_id(), Some(egg));

    let refused = fixture
        .service
        .export_configuration(&owner_actor(&fixture), server.id())
        .await
        .expect_err("an owner may not export the configuration");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
}

#[tokio::test]
async fn restore_records_report_completed_and_failed_status() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), true)
        .await
        .expect("the restore is queued");
    run_jobs(&fixture).await;
    let record = fixture
        .service
        .restore_status(&owner_actor(&fixture), server.id())
        .await
        .expect("status reads")
        .expect("a restore record exists");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Completed);
    assert_eq!(record.backup_id(), Some(backup.id()));
    assert!(record.truncate());
    assert!(record.started_at().is_some());
    assert!(record.completed_at().is_some());
    assert!(record.error().is_none());

    let node = NodeId::new();
    let failing = fixture_with(FakeNodeGateway::refusing(node, "archive corrupt"), node);
    let server = store_server(&failing, 5).await;
    let host = create_host(&failing, vec![node]).await;
    let backup = seed_successful_backup(&failing, &server, &host).await;
    failing
        .service
        .restore_hosted_backup(&owner_actor(&failing), backup.id(), false)
        .await
        .expect("the restore is queued");
    run_jobs(&failing).await;
    let record = failing
        .service
        .restore_status(&owner_actor(&failing), server.id())
        .await
        .expect("status reads")
        .expect("a restore record exists");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Failed);
    assert!(
        record
            .error()
            .is_some_and(|reason| reason.contains("archive corrupt")),
        "{:?}",
        record.error()
    );
    assert!(record.completed_at().is_some());
}

#[tokio::test]
async fn manual_backups_are_not_marked_scheduled() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let manual = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("backup runs");
    assert!(!manual.is_scheduled());
}
#[tokio::test]
async fn extension_backup_adapter_is_selectable_for_hosts() {
    let fixture = fixture();
    fixture
        .extensions
        .register(
            "backup-plus",
            domain_extensions::ResolvedExtensionPoints {
                backup_adapters: vec![domain_extensions::BackupAdapterDefinition {
                    name: "backblaze-b2".into(),
                    label: "Backblaze B2".into(),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register adapter");

    let schemas = fixture.service.host_schemas();
    assert!(schemas.iter().any(|schema| schema.name == "node_local"));
    assert!(schemas.iter().any(|schema| schema.name == "s3"));
    assert!(
        schemas
            .iter()
            .any(|schema| schema.name == "backblaze-b2" && !schema.builtin)
    );

    let host = fixture
        .service
        .create_host(
            &admin(),
            NewBackupHost {
                name: "b2".to_owned(),
                schema: "backblaze-b2".to_owned(),
                configuration: configuration(),
                nodes: Vec::new(),
            },
        )
        .await
        .expect("extension adapter host is created");
    assert_eq!(host.schema().as_str(), "backblaze-b2");

    let refused = fixture
        .service
        .create_host(
            &admin(),
            NewBackupHost {
                name: "unknown".to_owned(),
                schema: "unregistered".to_owned(),
                configuration: configuration(),
                nodes: Vec::new(),
            },
        )
        .await
        .expect_err("unregistered schema is refused");
    assert!(matches!(refused, DomainError::Validation { .. }));
}

#[tokio::test]
async fn stale_in_progress_backups_are_pruned_and_deletable() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut settings = BackupSettings::new(false, None);
    settings.set_prune_age_seconds(60).expect("a valid age");
    fixture
        .service
        .save_backup_settings(&admin(), settings)
        .await
        .expect("settings saved");

    let mut stale = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "stale".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    stale.set_locked(true);
    fixture.backups.create(&stale).await.expect("stored");
    fixture.clock.advance(120);
    let fresh = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "fresh".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    fixture.backups.create(&fresh).await.expect("stored");

    let pruned = fixture
        .service
        .prune_stale_backups()
        .await
        .expect("pruning runs");
    assert_eq!(pruned.len(), 1);
    assert_eq!(pruned[0].id(), stale.id());
    let stored = fixture
        .backups
        .find_by_id(stale.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(
        matches!(stored.status(), BackupStatus::Failed(_)),
        "{:?}",
        stored.status()
    );
    assert_eq!(stored.size_bytes(), 0);
    assert!(!stored.is_locked());
    assert!(stored.ensure_deletable().is_ok());

    let untouched = fixture
        .backups
        .find_by_id(fresh.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(untouched.is_in_progress());

    fixture
        .service
        .delete_backup(&admin(), stale.id())
        .await
        .expect("a pruned backup is deletable");
}

#[tokio::test]
async fn restore_from_s3_key_uses_the_host_store_and_notifies() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;

    let record = fixture
        .service
        .restore_from_s3_key(
            &admin(),
            server.id(),
            host.id(),
            "keys/nightly.tar.gz".to_owned(),
            true,
        )
        .await
        .expect("the S3 key restore is queued");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Running);
    assert_eq!(record.host_id(), Some(host.id()));
    assert_eq!(record.archive(), Some("keys/nightly.tar.gz"));
    assert!(record.backup_id().is_none());
    assert!(
        fixture.jobs.enqueued().iter().any(|job| matches!(
            job,
            domain_servers::job::Job::RestoreHosted { restore_id, .. }
                if *restore_id == record.id().as_uuid()
        )),
        "the restore is queued for the worker"
    );
    run_jobs(&fixture).await;
    let completed = fixture
        .restores
        .find_by_id(record.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(completed.status(), domain_backups::RestoreStatus::Completed);
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        fixture.gateway.calls().iter().any(|call| {
            call.contains("restore_backup_from_key")
                && call.contains("s3 keys/nightly.tar.gz truncate=true")
        }),
        "{:?}",
        fixture.gateway.calls()
    );
    let events = fixture.notifier.delivered_to(fixture.owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::RestoreCompleted { server_id, .. } if *server_id == server.id()
        )),
        "{events:?}"
    );
}

#[tokio::test]
async fn restore_from_public_url_downloads_and_private_addresses_are_rejected() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    fixture.resolver.resolve_to(
        "archive.example.com",
        vec!["93.184.216.34".parse().expect("an address")],
    );
    let record = fixture
        .service
        .restore_from_url(
            &admin(),
            server.id(),
            "https://archive.example.com/a.tar.gz".to_owned(),
            true,
        )
        .await
        .expect("the URL restore is queued");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Running);
    assert_eq!(
        record.source_url(),
        Some("https://archive.example.com/a.tar.gz")
    );
    run_jobs(&fixture).await;
    let completed = fixture
        .restores
        .find_by_id(record.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(completed.status(), domain_backups::RestoreStatus::Completed);
    assert!(
        fixture.gateway.calls().iter().any(|call| {
            call.contains("restore_backup_from_url")
                && call.contains("https://archive.example.com/a.tar.gz")
                && call.contains("truncate=true")
        }),
        "{:?}",
        fixture.gateway.calls()
    );
    let events = fixture.notifier.delivered_to(fixture.owner);
    assert!(
        events.iter().any(|event| matches!(
            event,
            NotificationEvent::RestoreCompleted { server_id, .. } if *server_id == server.id()
        )),
        "{events:?}"
    );

    fixture.resolver.resolve_to(
        "internal.example.com",
        vec!["10.0.0.5".parse().expect("an address")],
    );
    let error = fixture
        .service
        .restore_from_url(
            &admin(),
            server.id(),
            "https://internal.example.com/a.tar.gz".to_owned(),
            false,
        )
        .await
        .expect_err("a private resolved address is refused");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");

    let literal = fixture
        .service
        .restore_from_url(
            &admin(),
            server.id(),
            "http://127.0.0.1/a.tar.gz".to_owned(),
            false,
        )
        .await
        .expect_err("a private literal address is refused");
    assert!(
        matches!(literal, DomainError::Validation { .. }),
        "{literal}"
    );

    let refused = fixture
        .service
        .restore_from_url(
            &owner_actor(&fixture),
            server.id(),
            "https://archive.example.com/a.tar.gz".to_owned(),
            false,
        )
        .await
        .expect_err("only an administrator restores from a URL");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn restore_failures_from_url_and_key_notify_with_the_reason() {
    let node = NodeId::new();
    let fixture = fixture_with(FakeNodeGateway::refusing(node, "archive corrupt"), node);
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![node]).await;
    fixture.resolver.resolve_to(
        "archive.example.com",
        vec!["93.184.216.34".parse().expect("an address")],
    );

    let record = fixture
        .service
        .restore_from_url(
            &admin(),
            server.id(),
            "https://archive.example.com/a.tar.gz".to_owned(),
            false,
        )
        .await
        .expect("the URL restore is queued");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Running);
    run_jobs(&fixture).await;
    let record = fixture
        .service
        .restore_from_s3_key(
            &admin(),
            server.id(),
            host.id(),
            "keys/nightly.tar.gz".to_owned(),
            false,
        )
        .await
        .expect("the key restore is queued");
    assert_eq!(record.status(), domain_backups::RestoreStatus::Running);
    run_jobs(&fixture).await;

    let events = fixture.notifier.delivered_to(fixture.owner);
    let failures = events
        .iter()
        .filter(|event| matches!(event, NotificationEvent::RestoreFailed { .. }))
        .count();
    assert_eq!(failures, 2, "{events:?}");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn a_queued_backup_job_runs_once_and_a_retry_does_not_repeat_node_work() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let pending = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the backup is queued");
    let jobs = fixture.jobs.take();
    assert_eq!(jobs.len(), 1, "one backup job is queued");
    let domain_servers::job::Job::Backup { backup_id } = &jobs[0] else {
        panic!("expected a backup job, got {:?}", jobs[0]);
    };

    fixture
        .service
        .run_backup(BackupId::from_uuid(*backup_id))
        .await
        .expect("the backup job runs");
    fixture
        .service
        .run_backup(BackupId::from_uuid(*backup_id))
        .await
        .expect("the retried job is a no-op");

    let calls = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.starts_with("create_backup"))
        .count();
    assert_eq!(calls, 1, "the node runs the backup once");
    let stored = fixture
        .backups
        .find_by_id(pending.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), &BackupStatus::Successful);
}

#[tokio::test]
async fn a_retried_backup_job_does_not_repeat_node_work_while_the_node_is_working() {
    let fixture = fixture();
    fixture.gateway.set_backup_status("pending");
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let pending = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect("the backup is queued");
    let jobs = fixture.jobs.take();
    let domain_servers::job::Job::Backup { backup_id } = &jobs[0] else {
        panic!("expected a backup job, got {:?}", jobs[0]);
    };

    fixture
        .service
        .run_backup(BackupId::from_uuid(*backup_id))
        .await
        .expect("the backup job runs");
    fixture
        .service
        .run_backup(BackupId::from_uuid(*backup_id))
        .await
        .expect("the retried job is a no-op");

    let calls = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.starts_with("create_backup"))
        .count();
    assert_eq!(calls, 1, "{:?}", fixture.gateway.calls());
    let stored = fixture
        .backups
        .find_by_id(pending.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), &BackupStatus::Pending);
    assert!(stored.is_dispatched());
}

#[tokio::test]
async fn a_retried_hosted_restore_job_does_not_repeat_the_node_request() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;
    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), true)
        .await
        .expect("the restore is queued");
    let jobs = fixture.jobs.take();
    let domain_servers::job::Job::RestoreHosted { restore_id, actor } = &jobs[0] else {
        panic!("expected a restore job, got {:?}", jobs[0]);
    };
    let restore_id = RestoreId::from_uuid(*restore_id);
    let mut restore = fixture
        .restores
        .find_by_id(restore_id)
        .await
        .expect("lookup")
        .expect("present");
    restore.mark_dispatched(fixture.clock.now());
    fixture.restores.update(&restore).await.expect("stored");

    fixture
        .service
        .run_hosted_restore(restore_id, *actor)
        .await
        .expect("the retried job is a no-op");
    let calls = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.contains("restore_backup_from_store"))
        .count();
    assert_eq!(calls, 0, "{:?}", fixture.gateway.calls());
    let stored = fixture
        .restores
        .find_by_id(restore_id)
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), domain_backups::RestoreStatus::Running);
}

#[tokio::test]
async fn host_updates_audit_changed_fields_and_redact_configuration() {
    let fixture = fixture();
    let host = create_host(&fixture, vec![fixture.node]).await;
    let actor = admin();
    fixture
        .service
        .update_host(
            &actor,
            host.id(),
            BackupHostChanges {
                name: Some("renamed".to_owned()),
                configuration: Some(BTreeMap::from([(
                    "bucket".to_owned(),
                    "other-bucket".to_owned(),
                )])),
                ..BackupHostChanges::default()
            },
        )
        .await
        .expect("host updated");
    fixture
        .service
        .update_host(
            &actor,
            host.id(),
            BackupHostChanges {
                name: Some("renamed".to_owned()),
                ..BackupHostChanges::default()
            },
        )
        .await
        .expect("unchanged");

    let page = domain_audit::AuditRepository::query(
        fixture.activity.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminBackupHostUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("audit lists");
    assert_eq!(page.entries().len(), 1);
    let changes = page.entries()[0].changes();
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    assert_eq!(find("name").current(), Some(&serde_json::json!("renamed")));
    let configuration = find("configuration");
    assert!(configuration.is_redacted());
    assert_eq!(configuration.previous(), None);
    assert_eq!(configuration.current(), None);
    assert!(changes.iter().all(|change| change.field() != "schema"));
}

#[tokio::test]
async fn multipart_upload_state_survives_a_panel_restart() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "nightly".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    backup.set_node_id(Some(fixture.node));
    fixture.backups.create(&backup).await.expect("stored");

    let parts = fixture
        .service
        .remote_upload_parts(fixture.node, backup.id(), 10 * 1024 * 1024)
        .await
        .expect("parts are presigned");
    assert_eq!(parts.parts.len(), 2);
    assert_eq!(fixture.archive_transport.started().len(), 1);

    let completed = restarted_service(&fixture)
        .remote_report_backup(
            fixture.node,
            backup.id(),
            app_backups::RemoteBackupReport {
                checksum: "abc".to_owned(),
                checksum_type: "sha1".to_owned(),
                size: 2048,
                successful: true,
                parts: vec![
                    app_backups::RemoteBackupPart {
                        etag: "\"e1\"".to_owned(),
                        part_number: 1,
                    },
                    app_backups::RemoteBackupPart {
                        etag: "\"e2\"".to_owned(),
                        part_number: 2,
                    },
                ],
            },
        )
        .await
        .expect("the report completes the upload after a restart");
    assert_eq!(completed.status(), &BackupStatus::Successful);
    assert!(
        fixture
            .archive_transport
            .completed()
            .iter()
            .any(|(_, upload, parts)| upload == "upload-1" && parts.len() == 2),
        "{:?}",
        fixture.archive_transport.completed()
    );

    let mut failing = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "failing".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    failing.set_node_id(Some(fixture.node));
    fixture.backups.create(&failing).await.expect("stored");
    fixture
        .service
        .remote_upload_parts(fixture.node, failing.id(), 1024)
        .await
        .expect("parts are presigned");
    assert_eq!(fixture.archive_transport.started().len(), 2);

    restarted_service(&fixture)
        .remote_report_backup(
            fixture.node,
            failing.id(),
            app_backups::RemoteBackupReport {
                successful: false,
                ..app_backups::RemoteBackupReport::default()
            },
        )
        .await
        .expect("the failure aborts the upload after a restart");
    assert!(
        fixture
            .archive_transport
            .aborted()
            .iter()
            .any(|(_, upload)| upload == "upload-2"),
        "{:?}",
        fixture.archive_transport.aborted()
    );
}

#[tokio::test]
async fn panel_settings_throttle_limits_hosted_and_scheduled_creates() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let _host = create_host(&fixture, vec![fixture.node]).await;
    let current = fixture
        .panel_settings
        .load_panel_settings()
        .await
        .expect("panel settings read");
    let next = current
        .apply(&PanelSettingsUpdate {
            backup_throttle_limit: Some(1),
            backup_throttle_period_minutes: Some(60),
            ..PanelSettingsUpdate::default()
        })
        .expect("valid panel update");
    fixture
        .panel_settings
        .save_panel_settings(&next)
        .await
        .expect("panel settings saved");

    fixture
        .service
        .create_scheduled_backup(server.id())
        .await
        .expect("first scheduled backup fits");
    let scheduled = fixture
        .service
        .create_scheduled_backup(server.id())
        .await
        .expect_err("second scheduled backup is throttled");
    assert!(
        matches!(scheduled, DomainError::RateLimited { .. }),
        "{scheduled}"
    );
    let hosted = fixture
        .service
        .create_hosted_backup(&owner_actor(&fixture), server.id(), request(), false)
        .await
        .expect_err("hosted backup shares the panel throttle");
    assert!(
        matches!(hosted, DomainError::RateLimited { .. }),
        "{hosted}"
    );

    fixture.clock.advance(61 * 60);
    fixture
        .service
        .create_scheduled_backup(server.id())
        .await
        .expect("the window recovers");
}

async fn create_plan_for_host(
    fixture: &Fixture,
    host: &BackupHost,
    rotation: u32,
    chain_rotation: Option<u32>,
) -> domain_backups::BackupPlan {
    fixture
        .service
        .create_plan(
            admin().user_id,
            None,
            NewBackupPlan {
                name: "nightly".to_owned(),
                backup_type: BackupType::Full,
                scheme: BackupScheme::AlwaysFull,
                frequency_cron: "0 12 * * *".to_owned(),
                run_time: "12:00".to_owned(),
                rotation,
                chain_rotation,
                incremental_rotation: None,
                compression: false,
                process_priority: BackupPriority::Normal,
                io_priority: BackupPriority::Normal,
                io_speed_limit: 0,
                target: None,
                host_id: Some(host.id()),
                backup_limit: None,
                restore_limit: None,
            },
        )
        .await
        .expect("the plan is created")
}

#[tokio::test]
async fn scheduled_plan_runs_record_the_plan_and_rotate_hosted_backups() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let plan = create_plan_for_host(&fixture, &host, 2, None).await;

    let first = fixture
        .service
        .run_due_scheduled_backups()
        .await
        .expect("the plan runs");
    assert_eq!(first.len(), 1, "one server matched the plan");
    assert_eq!(first[0].plan_id(), Some(plan.id()));
    assert!(first[0].is_scheduled());
    run_jobs(&fixture).await;

    fixture.clock.advance(86_400);
    let second = fixture
        .service
        .run_due_scheduled_backups()
        .await
        .expect("the plan runs again");
    assert_eq!(second.len(), 1);
    run_jobs(&fixture).await;

    fixture.clock.advance(86_400);
    let third = fixture
        .service
        .run_due_scheduled_backups()
        .await
        .expect("the plan runs a third time");
    assert_eq!(third.len(), 1);
    run_jobs(&fixture).await;

    let history = fixture
        .service
        .server_history(server.id())
        .await
        .expect("history lists");
    assert_eq!(history.len(), 2, "rotation keeps two hosted backups");
    assert!(
        history
            .iter()
            .all(|backup| backup.plan_id() == Some(plan.id())),
        "hosted backups record their plan"
    );
    assert!(
        fixture
            .backups
            .find_by_id(first[0].id())
            .await
            .expect("lookup")
            .is_none(),
        "the oldest hosted backup is deleted"
    );
    assert!(
        fixture
            .backups
            .find_by_id(third[0].id())
            .await
            .expect("lookup")
            .is_some()
    );
}

#[tokio::test]
async fn scheduled_backups_skip_suspended_servers_and_record_the_skip() {
    let fixture = fixture();
    let mut server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let plan = create_plan_for_host(&fixture, &host, 2, None).await;
    server.suspend().expect("suspended");
    fixture.servers.update(&server).await.expect("stored");

    let ran = fixture
        .service
        .run_due_scheduled_backups()
        .await
        .expect("the plan runs");
    assert_eq!(ran.len(), 1);
    assert!(matches!(ran[0].status(), BackupStatus::Skipped(_)));
    assert_eq!(ran[0].plan_id(), Some(plan.id()));

    let history = fixture
        .service
        .server_history(server.id())
        .await
        .expect("history lists");
    assert_eq!(history.len(), 1);
    assert!(
        matches!(history[0].status(), BackupStatus::Skipped(reason) if reason.contains("suspended"))
    );
    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerBackupSkip),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    assert!(!page.entries().is_empty(), "the skip is recorded");

    let scheduled = fixture
        .service
        .create_scheduled_backup(server.id())
        .await
        .expect("the scheduled backup is skipped");
    assert!(matches!(scheduled.status(), BackupStatus::Skipped(_)));
}

#[tokio::test]
async fn chain_rotation_keeps_chain_members_together() {
    let fixture = fixture();
    let server = store_server(&fixture, 10).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let plan = create_plan_for_host(&fixture, &host, 10, Some(1)).await;

    let mut root_a = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "root-a".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("valid");
    root_a.set_plan_id(Some(plan.id()));
    root_a.set_backup_type(BackupType::Full);
    fixture.backups.create(&root_a).await.expect("stored");
    fixture.clock.advance(10);

    let mut child_a = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "child-a".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("valid");
    child_a.set_plan_id(Some(plan.id()));
    child_a.set_backup_type(BackupType::Incremental);
    child_a.set_parent(Some(root_a.id()));
    fixture.backups.create(&child_a).await.expect("stored");
    fixture.clock.advance(10);

    let mut root_b = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "root-b".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("valid");
    root_b.set_plan_id(Some(plan.id()));
    root_b.set_backup_type(BackupType::Full);
    fixture.backups.create(&root_b).await.expect("stored");

    let deleted = fixture
        .service
        .rotate(server.id())
        .await
        .expect("rotation runs");
    assert!(deleted.contains(&root_a.id()));
    assert!(deleted.contains(&child_a.id()));
    assert!(!deleted.contains(&root_b.id()));
    let remaining = fixture
        .service
        .server_history(server.id())
        .await
        .expect("history lists");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id(), root_b.id());
}

#[tokio::test]
async fn hosted_s3_and_url_restores_create_tasks_and_restore_the_server() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskType};

    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;

    fixture
        .service
        .restore_hosted_backup(&owner_actor(&fixture), backup.id(), true)
        .await
        .expect("the hosted restore is queued");
    let queued = fixture
        .tasks
        .list(&TaskFilter {
            task_type: Some(TaskType::Restore),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks list");
    assert_eq!(queued.len(), 1, "the hosted restore creates a task");
    assert_eq!(queued[0].status(), TaskStatus::Queued);
    let restoring = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restoring.status(), ServerStatus::RestoringBackup);
    run_jobs(&fixture).await;
    let completed = fixture
        .tasks
        .list(&TaskFilter {
            task_type: Some(TaskType::Restore),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks list");
    assert_eq!(completed[0].status(), TaskStatus::Succeeded);

    let queued_s3 = fixture
        .service
        .restore_from_s3_key(
            &admin(),
            server.id(),
            host.id(),
            "keys/nightly.tar.gz".to_owned(),
            true,
        )
        .await
        .expect("the S3 restore is queued");
    assert_eq!(queued_s3.status(), domain_backups::RestoreStatus::Running);
    run_jobs(&fixture).await;
    let after_s3 = fixture
        .tasks
        .list(&TaskFilter {
            task_type: Some(TaskType::Restore),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks list");
    assert_eq!(after_s3.len(), 2, "the S3 restore creates a task");
    assert_eq!(after_s3[1].status(), TaskStatus::Succeeded);

    fixture.resolver.resolve_to(
        "archive.example.com",
        vec!["93.184.216.34".parse().expect("an address")],
    );
    let queued_url = fixture
        .service
        .restore_from_url(
            &admin(),
            server.id(),
            "https://archive.example.com/a.tar.gz".to_owned(),
            true,
        )
        .await
        .expect("the URL restore is queued");
    assert_eq!(queued_url.status(), domain_backups::RestoreStatus::Running);
    run_jobs(&fixture).await;
    let after_url = fixture
        .tasks
        .list(&TaskFilter {
            task_type: Some(TaskType::Restore),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks list");
    assert_eq!(after_url.len(), 3, "the URL restore creates a task");
    assert_eq!(after_url[2].status(), TaskStatus::Succeeded);
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn legacy_manual_backup_enqueues_a_job_and_completes_on_the_node() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let destination = create_destination(&fixture).await;

    let backup = fixture
        .service
        .create_backup(
            server.id(),
            destination.id(),
            None,
            BackupType::Full,
            Some(fixture.owner),
            None,
            fixture.clock.now(),
        )
        .await
        .expect("the backup is queued");
    assert_eq!(backup.status(), &BackupStatus::Pending);
    assert_eq!(backup.destination_id(), Some(destination.id()));
    let jobs = fixture.jobs.take();
    assert_eq!(jobs.len(), 1, "one backup job is queued");
    assert!(matches!(
        &jobs[0],
        domain_servers::job::Job::Backup { backup_id } if *backup_id == backup.id().as_uuid()
    ));

    fixture
        .service
        .run_backup(backup.id())
        .await
        .expect("the backup job runs");
    let stored = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), &BackupStatus::Successful);
    assert_eq!(stored.checksum(), Some("fake-checksum"));
    assert!(stored.size_bytes() >= 1024);
    assert!(stored.archive_path().is_some());
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("create_backup fake-container")
                && call.contains("node_local")),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn legacy_backup_limit_and_concurrent_creates_are_serialized() {
    let fixture = fixture();
    let server = store_server(&fixture, 1).await;
    let destination = create_destination(&fixture).await;
    let now = fixture.clock.now();

    let (first, second) = tokio::join!(
        fixture.service.create_backup(
            server.id(),
            destination.id(),
            None,
            BackupType::Full,
            Some(fixture.owner),
            None,
            now,
        ),
        fixture.service.create_backup(
            server.id(),
            destination.id(),
            None,
            BackupType::Full,
            Some(fixture.owner),
            None,
            now,
        ),
    );
    let accepted = [first, second].into_iter().flatten().count();
    assert_eq!(accepted, 1, "exactly one create wins the limit");
    assert_eq!(
        fixture
            .backups
            .list_by_server(server.id())
            .await
            .expect("lists")
            .len(),
        1
    );

    let zero = store_server(&fixture, 0).await;
    let refused = fixture
        .service
        .create_backup(
            zero.id(),
            destination.id(),
            None,
            BackupType::Full,
            Some(fixture.owner),
            None,
            now,
        )
        .await
        .expect_err("a zero limit refuses backups");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");
}

#[tokio::test]
async fn scheduled_plan_targeting_a_legacy_destination_stores_there() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let destination = create_destination(&fixture).await;
    let plan = fixture
        .service
        .create_plan(
            admin().user_id,
            None,
            NewBackupPlan {
                name: "nightly".to_owned(),
                backup_type: BackupType::Full,
                scheme: BackupScheme::AlwaysFull,
                frequency_cron: "0 12 * * *".to_owned(),
                run_time: "12:00".to_owned(),
                rotation: 2,
                chain_rotation: None,
                incremental_rotation: None,
                compression: false,
                process_priority: BackupPriority::Normal,
                io_priority: BackupPriority::Normal,
                io_speed_limit: 0,
                target: Some(destination.id()),
                host_id: None,
                backup_limit: None,
                restore_limit: None,
            },
        )
        .await
        .expect("the plan is created");

    let created = fixture
        .service
        .run_due_scheduled_backups()
        .await
        .expect("the plan runs");
    assert_eq!(created.len(), 1, "one server matched the plan");
    assert_eq!(created[0].server_id(), server.id());
    assert_eq!(created[0].plan_id(), Some(plan.id()));
    assert_eq!(created[0].destination_id(), Some(destination.id()));
    assert_eq!(created[0].host_id(), None);
    assert!(created[0].is_scheduled());
    run_jobs(&fixture).await;

    let stored = fixture
        .backups
        .find_by_id(created[0].id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), &BackupStatus::Successful);
    assert_eq!(stored.destination_id(), Some(destination.id()));
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("create_backup") && call.contains("node_local")),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn legacy_destination_backup_downloads_deletes_and_restores_through_the_destination() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let destination = create_destination(&fixture).await;
    let queued = fixture
        .service
        .create_backup(
            server.id(),
            destination.id(),
            None,
            BackupType::Full,
            Some(fixture.owner),
            None,
            fixture.clock.now(),
        )
        .await
        .expect("the backup is queued");
    run_jobs(&fixture).await;
    let backup = fixture
        .backups
        .find_by_id(queued.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(backup.status(), &BackupStatus::Successful);
    let actor = owner_actor(&fixture);

    fixture.gateway.set_backup_archive(b"legacy-bytes".to_vec());
    set_backup_checksum(&fixture, backup.id(), 12, &hex_sha256(b"legacy-bytes")).await;
    let link = fixture
        .service
        .download_link(&actor, backup.id())
        .await
        .expect("the download link is minted");
    let token = link
        .url
        .strip_prefix("/api/v1/signed/backups/")
        .expect("a token");
    let bytes = fixture
        .service
        .download_archive(token)
        .await
        .expect("the archive downloads");
    assert_eq!(bytes, b"legacy-bytes");
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("download_backup") && call.contains("node_local")),
        "{:?}",
        fixture.gateway.calls()
    );

    fixture
        .service
        .restore(backup.id(), domain_audit::AuditContext::user(fixture.owner))
        .await
        .expect("the restore is queued");
    let restores = fixture
        .restores
        .list_by_server(server.id())
        .await
        .expect("restores list");
    assert_eq!(restores.len(), 1);
    assert_eq!(restores[0].destination_id(), Some(destination.id()));
    assert!(
        fixture
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Restore { .. })),
        "the restore job is queued"
    );

    fixture
        .service
        .delete_backup(&actor, backup.id())
        .await
        .expect("the backup deletes");
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("delete_backup") && call.contains("node_local")),
        "{:?}",
        fixture.gateway.calls()
    );
    assert!(
        fixture
            .backups
            .find_by_id(backup.id())
            .await
            .expect("lookup")
            .is_none()
    );
}

#[tokio::test]
async fn object_scoped_upload_parts_and_node_store_carry_expiry_and_no_credentials() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "nightly".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    backup.set_node_id(Some(fixture.node));
    fixture.backups.create(&backup).await.expect("stored");

    let parts = fixture
        .service
        .remote_upload_parts(fixture.node, backup.id(), 10 * 1024 * 1024)
        .await
        .expect("parts are issued");
    assert_eq!(parts.parts.len(), 2);
    let expected_expiry = fixture.clock.now() + jiff::SignedDuration::from_secs(900);
    for part in &parts.parts {
        assert!(part.url.contains("X-Amz-Expires=900"), "{}", part.url);
        assert_eq!(part.expires_at, expected_expiry);
    }

    let successful = seed_successful_backup(&fixture, &server, &host).await;
    set_backup_checksum(&fixture, successful.id(), 13, &hex_sha256(b"archive-bytes")).await;
    fixture
        .gateway
        .set_backup_archive(b"archive-bytes".to_vec());
    let link = fixture
        .service
        .download_link(&owner_actor(&fixture), successful.id())
        .await
        .expect("link minted");
    let token = link
        .url
        .strip_prefix("/api/v1/signed/backups/")
        .expect("a token");
    let _download = fixture
        .service
        .open_download(token)
        .await
        .expect("the download opens");

    let request = fixture
        .tunnel
        .downloads()
        .into_iter()
        .next()
        .expect("one download request");
    let store = request.store();
    assert_eq!(store.schema, "s3");
    assert!(
        store.configuration.contains_key("presigned_get_url"),
        "the node receives an object-scoped URL: {:?}",
        store.configuration
    );
    for secret in ["access_key", "secret_key", "session_token"] {
        assert!(
            !store.configuration.contains_key(secret),
            "the node receives no long-lived credential `{secret}`"
        );
    }
    assert!(
        fixture
            .archive_transport
            .downloads()
            .iter()
            .any(|(location, expires)| location == "/backups/seeded.tar.gz" && *expires == 900),
        "{:?}",
        fixture.archive_transport.downloads()
    );
}

#[tokio::test]
async fn streamed_download_verifies_checksum_and_cancels_on_drop() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let backup = seed_successful_backup(&fixture, &server, &host).await;
    set_backup_checksum(&fixture, backup.id(), 13, &hex_sha256(b"archive-bytes")).await;
    fixture
        .gateway
        .set_backup_archive(b"archive-bytes".to_vec());
    let link = fixture
        .service
        .download_link(&owner_actor(&fixture), backup.id())
        .await
        .expect("link minted");
    let token = link
        .url
        .strip_prefix("/api/v1/signed/backups/")
        .expect("a token");

    let mut download = fixture
        .service
        .open_download(token)
        .await
        .expect("the download opens");
    assert_eq!(
        download.next_chunk().await.expect("chunk"),
        Some(b"archive-bytes".to_vec())
    );
    assert_eq!(download.next_chunk().await.expect("end"), None);
    drop(download);

    let mut cancelled = fixture
        .service
        .open_download(token)
        .await
        .expect("a second download opens");
    assert!(cancelled.next_chunk().await.expect("chunk").is_some());
    drop(cancelled);
    assert!(fixture.tunnel.cancelled() >= 1);

    set_backup_checksum(&fixture, backup.id(), 13, &"0".repeat(64)).await;
    let error = fixture
        .service
        .download_archive(token)
        .await
        .expect_err("a checksum mismatch fails the download");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    let failed = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(
        matches!(failed.status(), BackupStatus::Failed(_)),
        "{:?}",
        failed.status()
    );
}

#[tokio::test]
async fn streamed_upload_is_finalized_by_the_panel_and_rejects_partial_archives() {
    let cancel_fixture = fixture();
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "uploaded".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    backup.set_node_id(Some(fixture.node));
    fixture.backups.create(&backup).await.expect("stored");
    let chunks = vec![b"part-one".to_vec(), b"part-two".to_vec()];
    let uploaded = fixture
        .service
        .upload_archive(fixture.node, backup.id(), &chunks)
        .await
        .expect("the panel finalizes the upload");
    assert_eq!(uploaded.status(), &BackupStatus::Successful);
    assert_eq!(
        uploaded.checksum(),
        Some(hex_sha256(b"part-onepart-two").as_str())
    );
    assert_eq!(
        fixture.tunnel.uploaded(),
        vec![b"part-onepart-two".to_vec()]
    );
    let request = fixture
        .tunnel
        .uploads()
        .into_iter()
        .next()
        .expect("one upload request");
    assert!(
        request
            .store()
            .configuration
            .contains_key("presigned_put_url"),
        "the node receives an object-scoped upload URL: {:?}",
        request.store().configuration
    );
    assert!(!request.store().configuration.contains_key("secret_key"));

    let mut rejected = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "rejected".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    rejected.set_node_id(Some(fixture.node));
    fixture.backups.create(&rejected).await.expect("stored");
    fixture
        .tunnel
        .reject_uploads("the archive checksum does not match");
    let failed = fixture
        .service
        .upload_archive(fixture.node, rejected.id(), &chunks)
        .await
        .expect("the panel records the node refusal");
    assert!(
        matches!(failed.status(), BackupStatus::Failed(_)),
        "{:?}",
        failed.status()
    );
    assert_eq!(
        fixture.tunnel.uploaded(),
        vec![b"part-onepart-two".to_vec()],
        "the partial archive is not committed"
    );

    let cancel_server = store_server(&cancel_fixture, 5).await;
    let cancel_host = create_host(&cancel_fixture, vec![cancel_fixture.node]).await;
    let mut cancelling = Backup::new_hosted(
        BackupId::new(),
        cancel_server.id(),
        cancel_host.id(),
        "cancelled".to_owned(),
        Some(cancel_fixture.owner),
        cancel_fixture.clock.now(),
    )
    .expect("a valid backup");
    cancelling.set_node_id(Some(cancel_fixture.node));
    cancel_fixture
        .backups
        .create(&cancelling)
        .await
        .expect("stored");
    cancel_fixture.tunnel.fail_send_after(0);
    let error = cancel_fixture
        .service
        .upload_archive(cancel_fixture.node, cancelling.id(), &chunks)
        .await
        .expect_err("a closed upload fails");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert!(cancel_fixture.tunnel.cancelled() >= 1);
    assert_eq!(cancel_fixture.tunnel.uploaded(), Vec::<Vec<u8>>::new());
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers panel completion, failure abort, and deletion"
)]
#[tokio::test]
async fn panel_finalizes_completion_and_deletion_and_never_the_node() {
    let fixture = fixture();
    let server = store_server(&fixture, 5).await;
    let host = create_host(&fixture, vec![fixture.node]).await;
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "completed".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    backup.set_node_id(Some(fixture.node));
    fixture.backups.create(&backup).await.expect("stored");
    fixture
        .service
        .remote_upload_parts(fixture.node, backup.id(), 1024)
        .await
        .expect("parts are issued");
    let completed = fixture
        .service
        .remote_report_backup(
            fixture.node,
            backup.id(),
            app_backups::RemoteBackupReport {
                checksum: "sha256:abc".to_owned(),
                checksum_type: "sha256".to_owned(),
                size: 1024,
                successful: true,
                parts: vec![app_backups::RemoteBackupPart {
                    etag: "\"e1\"".to_owned(),
                    part_number: 1,
                }],
            },
        )
        .await
        .expect("the panel finalizes the completion");
    assert_eq!(completed.status(), &BackupStatus::Successful);
    assert_eq!(
        fixture.archive_transport.completed().len(),
        1,
        "the panel completes the S3 multipart upload"
    );
    assert_eq!(fixture.archive_transport.aborted(), Vec::new());

    let mut failing = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "failed".to_owned(),
        Some(fixture.owner),
        fixture.clock.now(),
    )
    .expect("a valid backup");
    failing.set_node_id(Some(fixture.node));
    fixture.backups.create(&failing).await.expect("stored");
    fixture
        .service
        .remote_upload_parts(fixture.node, failing.id(), 1024)
        .await
        .expect("parts are issued");
    let failed = fixture
        .service
        .remote_report_backup(
            fixture.node,
            failing.id(),
            app_backups::RemoteBackupReport {
                successful: false,
                ..app_backups::RemoteBackupReport::default()
            },
        )
        .await
        .expect("the panel records the failure");
    assert!(matches!(failed.status(), BackupStatus::Failed(_)));
    assert_eq!(
        fixture.archive_transport.aborted().len(),
        1,
        "the panel aborts the failed multipart upload"
    );
    assert_eq!(fixture.archive_transport.completed().len(), 1);

    let deletable = seed_successful_backup(&fixture, &server, &host).await;
    fixture
        .service
        .delete_backup(&owner_actor(&fixture), deletable.id())
        .await
        .expect("the panel deletes the backup");
    assert!(
        fixture
            .archive_transport
            .deletes()
            .iter()
            .any(|(location, expires)| location == "/backups/seeded.tar.gz" && *expires == 900),
        "{:?}",
        fixture.archive_transport.deletes()
    );
    assert!(
        fixture
            .backups
            .find_by_id(deletable.id())
            .await
            .expect("lookup")
            .is_none()
    );
}

async fn set_backup_checksum(fixture: &Fixture, id: BackupId, size: u64, checksum: &str) {
    let mut backup = fixture
        .backups
        .find_by_id(id)
        .await
        .expect("lookup")
        .expect("present");
    let archive = backup.archive_path().expect("archive").to_owned();
    backup.complete_success(archive, size, checksum.to_owned(), fixture.clock.now());
    fixture.backups.update(&backup).await.expect("updated");
}
fn hex_sha256(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    hasher.update(bytes);
    let mut encoded = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(encoded, "{byte:02x}");
    }
    encoded
}
