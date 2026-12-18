//! Operations use cases: tasks, bulk actions, and CPU auto-suspension.

use std::sync::Arc;

use app_operations::OperationsService;
use domain_audit::{AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType};
use domain_operations::{
    BulkAction, CpuAutoSuspendPolicy, fakes::InMemoryMonitoringRepository,
    fakes::InMemoryTaskRepository,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};

fn at(second: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(second).expect("a valid timestamp")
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

fn running_server(owner: ServerOwner, node: NodeId) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        owner,
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("the server runs");

    server
}

struct Fixture {
    service: OperationsService,
    servers: Arc<InMemoryServerRepository>,
    audit: domain_audit::AuditContract,
}

fn fixture() -> Fixture {
    let tasks = Arc::new(InMemoryTaskRepository::default());
    let monitoring = Arc::new(InMemoryMonitoringRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let service = OperationsService::new(tasks, monitoring, servers.clone(), audit.sink.clone());

    Fixture {
        service,
        servers,
        audit,
    }
}

async fn entries_for(
    contract: &domain_audit::AuditContract,
    event: AuditEvent,
) -> Vec<domain_audit::AuditEntry> {
    contract
        .repository
        .query(
            &AuditQuery {
                event: Some(event),
                ..AuditQuery::default()
            },
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("the audit query succeeds")
        .into_entries()
}

#[tokio::test]
async fn cpu_auto_suspend_records_policy_sample_subjects_and_transition() {
    let fixture = fixture();
    let organization = OrganizationId::new();
    let node = NodeId::new();
    let server = running_server(ServerOwner::Organization(organization), node);
    fixture.servers.create(&server).await.expect("stored");
    let policy = CpuAutoSuspendPolicy::new(true, 90, 5).expect("a valid policy");

    fixture
        .service
        .record_server_sample(server.id(), "cpu".to_owned(), 95.5, &policy, 6, at(100))
        .await
        .expect("the sample is recorded");

    let decisions = entries_for(&fixture.audit, AuditEvent::SystemCpuAutoSuspend).await;
    assert_eq!(decisions.len(), 1);
    let decision = &decisions[0];
    assert_eq!(decision.actor().kind(), "system");
    assert_eq!(decision.actor().label(), "monitoring");
    assert_eq!(decision.actor().role(), Some("cpu_auto_suspend"));
    assert_eq!(decision.outcome(), AuditOutcome::Success);
    assert_eq!(decision.server_id(), Some(server.id()));
    assert_eq!(decision.node_id(), Some(node));
    assert_eq!(decision.organization_id(), Some(organization));
    assert!(
        decision
            .subjects()
            .iter()
            .any(|subject| subject.kind() == SubjectType::Server)
    );
    assert!(
        decision
            .subjects()
            .iter()
            .any(|subject| subject.kind() == SubjectType::Organization)
    );
    assert!(
        decision
            .subjects()
            .iter()
            .any(|subject| subject.kind() == SubjectType::Node)
    );
    assert_eq!(decision.properties()["threshold_percent"], 90);
    assert_eq!(decision.properties()["window_minutes"], 5);
    assert_eq!(decision.properties()["sustained_minutes"], 6);
    assert_eq!(decision.properties()["sample_value"], 95.5);

    let transitions = entries_for(&fixture.audit, AuditEvent::ServerStatusChanged).await;
    assert_eq!(transitions.len(), 1);
    let transition = &transitions[0];
    assert_eq!(transition.actor().kind(), "system");
    assert_eq!(transition.properties()["previous_status"], "running");
    assert_eq!(transition.properties()["status"], "suspended");
    assert_eq!(transition.properties()["cause"], "cpu_auto_suspend");
    assert_eq!(transition.organization_id(), Some(organization));

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server exists");
    assert!(stored.is_suspended());
}

#[tokio::test]
async fn a_sample_that_does_not_trigger_suspension_creates_no_entry() {
    let fixture = fixture();
    let server = running_server(ServerOwner::User(UserId::new()), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");
    let policy = CpuAutoSuspendPolicy::new(true, 90, 5).expect("a valid policy");

    fixture
        .service
        .record_server_sample(server.id(), "cpu".to_owned(), 10.0, &policy, 6, at(100))
        .await
        .expect("the sample is recorded");

    let page = fixture
        .audit
        .repository
        .query(
            &AuditQuery::default(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("the audit query succeeds");
    assert_eq!(page.entries(), &[] as &[domain_audit::AuditEntry]);
}

#[tokio::test]
async fn bulk_action_records_the_manual_status_transition() {
    let fixture = fixture();
    let actor = UserId::new();
    let mut server = running_server(ServerOwner::User(actor), NodeId::new());
    server.mark_stopped().expect("stopped");
    fixture.servers.create(&server).await.expect("stored");
    assert_eq!(server.status(), ServerStatus::Stopped);

    fixture
        .service
        .bulk_action(BulkAction::Start, &[server.id()], actor, at(100))
        .await
        .expect("the bulk action runs");

    let transitions = entries_for(&fixture.audit, AuditEvent::ServerStatusChanged).await;
    assert_eq!(transitions.len(), 1);
    let transition = &transitions[0];
    assert_eq!(transition.actor().user_id(), Some(actor));
    assert_eq!(transition.outcome(), AuditOutcome::Success);
    assert_eq!(transition.properties()["previous_status"], "stopped");
    assert_eq!(transition.properties()["status"], "running");
    assert_eq!(transition.properties()["cause"], "bulk_start");
    let change = transition
        .changes()
        .iter()
        .find(|change| change.field() == "status")
        .expect("status change recorded");
    assert_eq!(change.previous(), Some(&serde_json::json!("stopped")));
    assert_eq!(change.current(), Some(&serde_json::json!("running")));
}

#[tokio::test]
async fn bulk_suspend_records_the_suspension() {
    let fixture = fixture();
    let actor = UserId::new();
    let server = running_server(ServerOwner::User(actor), NodeId::new());
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .bulk_action(BulkAction::Suspend, &[server.id()], actor, at(100))
        .await
        .expect("the bulk action runs");

    let suspended = entries_for(&fixture.audit, AuditEvent::ServerSuspended).await;
    assert_eq!(suspended.len(), 1);
    assert_eq!(suspended[0].actor().user_id(), Some(actor));
    assert_eq!(suspended[0].properties()["cause"], "bulk_suspend");
}
