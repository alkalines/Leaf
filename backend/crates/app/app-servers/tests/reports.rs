//! Node-reported install, archive, and container status handling.

use std::sync::Arc;

use app_servers::reports::NodeReportService;
use domain_audit::{
    ActivityQuery, ActivityScope, AuditEvent, AuditQuery as LedgerQuery, AuditScope,
};
use domain_backups::fakes::InMemoryRestoreRepository;
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::clock::Clock;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, ServerId, UserId};

struct Fixture {
    service: NodeReportService,
    servers: Arc<InMemoryServerRepository>,
    audit: domain_audit::AuditContract,
    clock: Arc<FixedClock>,
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("a valid instant")
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(5)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

fn fixture() -> Fixture {
    let servers = Arc::new(InMemoryServerRepository::default());
    let restores = Arc::new(InMemoryRestoreRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let clock = Arc::new(FixedClock::new(at(1_000)));
    let service = NodeReportService::new(
        servers.clone(),
        restores,
        jobs,
        audit.sink.clone(),
        clock.clone(),
    );
    Fixture {
        service,
        servers,
        audit,
        clock,
    }
}

async fn store_server(fixture: &Fixture, node: NodeId) -> ServerId {
    let server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    let id = server.id();
    fixture.servers.create(&server).await.expect("stored");
    id
}

async fn stored_server(fixture: &Fixture, id: ServerId) -> Server {
    fixture
        .servers
        .find_by_id(id)
        .await
        .expect("found")
        .expect("present")
}

#[tokio::test]
async fn container_status_is_recorded_only_for_the_reporting_nodes_server() {
    let fixture = fixture();
    let node = NodeId::new();
    let other_node = NodeId::new();
    let server_id = store_server(&fixture, node).await;
    let server = stored_server(&fixture, server_id).await;
    assert_eq!(
        fixture.service.effective_status(&server),
        ServerStatus::Provisioning
    );

    fixture
        .service
        .report_container_status(other_node, server_id, ServerStatus::Stopped)
        .await
        .expect("a foreign report is ignored");
    assert_eq!(
        fixture.service.effective_status(&server),
        ServerStatus::Provisioning
    );

    fixture
        .service
        .report_container_status(node, server_id, ServerStatus::Running)
        .await
        .expect("recorded");
    assert_eq!(
        fixture.service.effective_status(&server),
        ServerStatus::Running
    );

    fixture
        .service
        .report_container_status(node, ServerId::new(), ServerStatus::Stopped)
        .await
        .expect("an unknown server is ignored");
}

#[tokio::test]
async fn an_install_report_updates_the_owned_server_and_ignores_a_foreign_node() {
    let fixture = fixture();
    let node = NodeId::new();
    let other_node = NodeId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.start_install().expect("install starts");
    let server_id = server.id();
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .report_install(other_node, server_id, true, false)
        .await
        .expect("a foreign report is ignored");
    assert_eq!(
        stored_server(&fixture, server_id).await.status(),
        ServerStatus::Installing
    );

    fixture
        .service
        .report_install(node, server_id, true, false)
        .await
        .expect("recorded");
    let updated = stored_server(&fixture, server_id).await;
    assert_eq!(updated.status(), ServerStatus::Running);
    assert!(updated.is_installed());

    let ledger = fixture
        .audit
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert!(
        ledger
            .entries()
            .iter()
            .any(|entry| entry.event() == AuditEvent::ServerInstallComplete),
        "the install completion is audited"
    );
    let activity = fixture
        .audit
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(activity.entries().len(), 1);
    assert_eq!(
        activity.entries()[0].occurred_at(),
        fixture.clock.now(),
        "the activity uses the service clock"
    );
}

#[tokio::test]
async fn a_failed_install_report_marks_the_server_failed() {
    let fixture = fixture();
    let node = NodeId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.start_install().expect("install starts");
    let server_id = server.id();
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .report_install(node, server_id, false, false)
        .await
        .expect("recorded");
    assert_eq!(
        stored_server(&fixture, server_id).await.status(),
        ServerStatus::InstallFailed
    );
}

#[tokio::test]
async fn an_archive_report_records_activity_for_the_owned_server() {
    let fixture = fixture();
    let node = NodeId::new();
    let other_node = NodeId::new();
    let server_id = store_server(&fixture, node).await;

    fixture
        .service
        .report_archive(other_node, server_id, true)
        .await
        .expect("a foreign report is ignored");
    fixture
        .service
        .report_archive(node, server_id, true)
        .await
        .expect("recorded");

    let activity = fixture
        .audit
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(activity.entries().len(), 1);
    assert_eq!(activity.entries()[0].event(), AuditEvent::ServerArchive);
    assert_eq!(activity.entries()[0].properties()["successful"], true);
}
