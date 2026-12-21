//! Observed-state reconciliation: lifecycle correlation, drift, orphans, missing
//! instances, and restart recovery.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app_servers::reconciliation::{
    DRIFT_BACKOFF_INITIAL_SECS, DRIFT_PERSISTENT_AFTER_ATTEMPTS, INTERRUPTED_BY_RESTART,
    NodeResync, ReconciliationService,
};
use async_trait::async_trait;
use domain_backups::fakes::InMemoryRestoreRepository;
use domain_backups::{RestoreId, RestoreRecord, RestoreRepository as _, RestoreStatus};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{
    FirewallEnforcement, InstanceKind, Node, NodeCapabilities, NodeHealth, NodeObservedState,
    NodeRepository as _, NodeStatus, ObservedInstance, ObservedLifecycle as NodeLifecycle,
};
use domain_operations::fakes::InMemoryTaskRepository;
use domain_operations::{
    Task, TaskFilter, TaskId, TaskRepository as _, TaskStatus, TaskSubject, TaskType,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{
    ObservedInstanceState, ObservedLifecycle, Server, ServerKind, ServerOwner,
    ServerRepository as _, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, ServerId, UserId};

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("a valid instant")
}

fn start_time() -> jiff::Timestamp {
    at("2026-12-15T10:00:00Z")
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

fn server_in(node: NodeId, provider_id: &str, status: ServerStatus) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        format!("srv-{provider_id}"),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some(provider_id.to_owned()));
    match status {
        ServerStatus::Provisioning => {}
        ServerStatus::Running => server.mark_running().expect("a provisioning server runs"),
        ServerStatus::Stopped => {
            server.mark_running().expect("a provisioning server runs");
            server.mark_stopped().expect("a running server stops");
        }
        ServerStatus::Suspended => {
            server.mark_running().expect("a provisioning server runs");
            server.suspend().expect("a running server suspends");
        }
        ServerStatus::Error => server.mark_failed("boom"),
        ServerStatus::Installing => server.start_install().expect("provisioning installs"),
        ServerStatus::RestoringBackup => {
            server.mark_running().expect("a provisioning server runs");
            server.mark_stopped().expect("a running server stops");
            server.begin_restore().expect("a stopped server restores");
        }
        other => panic!("unsupported seeded status {other}"),
    }
    server
}

fn snapshot(
    boot_id: &str,
    revision: u64,
    health: NodeHealth,
    instances: Vec<ObservedInstance>,
) -> NodeObservedState {
    NodeObservedState::new(
        boot_id,
        revision,
        start_time(),
        health,
        BTreeMap::new(),
        NodeCapabilities::default(),
        Vec::new(),
        FirewallEnforcement::Enforced,
        None,
        instances,
    )
    .expect("a valid snapshot")
}

fn observed(
    provider_id: &str,
    lifecycle: NodeLifecycle,
    operation: Option<(&str, Option<u8>, Option<&str>)>,
    updated_at: jiff::Timestamp,
) -> ObservedInstance {
    let instance =
        ObservedInstance::new(provider_id, InstanceKind::Container, lifecycle, updated_at)
            .expect("a valid observed instance");
    match operation {
        Some((operation_id, progress, step)) => instance
            .with_operation(operation_id, progress, step)
            .expect("valid operation fields"),
        None => instance,
    }
}

#[derive(Default)]
struct RecordingResync {
    snapshots: Mutex<Vec<NodeId>>,
    pushes: Mutex<Vec<NodeId>>,
}

impl RecordingResync {
    fn snapshots(&self) -> Vec<NodeId> {
        self.snapshots
            .lock()
            .expect("the resync lock is not poisoned")
            .clone()
    }

    fn pushes(&self) -> Vec<NodeId> {
        self.pushes
            .lock()
            .expect("the resync lock is not poisoned")
            .clone()
    }
}

#[async_trait]
impl NodeResync for RecordingResync {
    async fn request_snapshot(&self, node: NodeId) -> Result<(), DomainError> {
        self.snapshots
            .lock()
            .expect("the resync lock is not poisoned")
            .push(node);
        Ok(())
    }

    async fn push_pending_config(&self, node: NodeId) -> Result<(), DomainError> {
        self.pushes
            .lock()
            .expect("the resync lock is not poisoned")
            .push(node);
        Ok(())
    }
}

struct Fixture {
    service: ReconciliationService,
    servers: Arc<InMemoryServerRepository>,
    nodes: Arc<InMemoryNodeRepository>,
    gateway: Arc<FakeNodeGateway>,
    tasks: Arc<InMemoryTaskRepository>,
    restores: Arc<InMemoryRestoreRepository>,
    resync: Arc<RecordingResync>,
    clock: FixedClock,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let node = Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    nodes.create(&node).await.expect("the node is stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let tasks = Arc::new(InMemoryTaskRepository::default());
    let restores = Arc::new(InMemoryRestoreRepository::default());
    let resync = Arc::new(RecordingResync::default());
    let clock = FixedClock::new(start_time());
    let service = ReconciliationService::new(
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        tasks.clone(),
        restores.clone(),
        resync.clone(),
        Arc::new(clock.clone()),
    );

    Fixture {
        service,
        servers,
        nodes,
        gateway,
        tasks,
        restores,
        resync,
        clock,
        node: node.id(),
    }
}

fn power_calls(gateway: &FakeNodeGateway, provider_id: &str) -> usize {
    gateway
        .calls()
        .iter()
        .filter(|call| call.starts_with(&format!("power:{provider_id}:")))
        .count()
}

#[tokio::test]
async fn observed_lifecycle_is_recorded_beside_server_status() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");
    let updated = at("2026-12-15T09:59:00Z");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![observed(
            "p1",
            NodeLifecycle::Starting,
            Some(("op-1", Some(42), Some("booting"))),
            updated,
        )],
    );

    let outcome = fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");
    assert_eq!(outcome.recorded(), 1);

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
    let observed = stored.observed_instance().expect("observed state recorded");
    assert_eq!(observed.lifecycle(), ObservedLifecycle::Starting);
    assert_eq!(observed.operation_id(), Some("op-1"));
    assert_eq!(observed.progress(), Some(42));
    assert_eq!(observed.step(), Some("booting"));
    assert_eq!(observed.updated_at(), updated);
    assert_eq!(observed.observed_at(), start_time());

    let direct = ObservedInstanceState::new(ObservedLifecycle::Stopped, updated, start_time())
        .expect("a valid observation");
    let updated_server = fixture
        .service
        .record_observed_instance(server.id(), direct.clone())
        .await
        .expect("recorded");
    assert_eq!(updated_server.status(), ServerStatus::Running);
    assert_eq!(updated_server.observed_instance(), Some(&direct));
}

#[tokio::test]
async fn invalid_observed_transition_is_recorded_without_changing_status() {
    let fixture = fixture().await;
    let installing = server_in(fixture.node, "p1", ServerStatus::Installing);
    let provisioning = server_in(fixture.node, "p2", ServerStatus::Provisioning);
    fixture.servers.create(&installing).await.expect("stored");
    fixture.servers.create(&provisioning).await.expect("stored");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![
            observed("p1", NodeLifecycle::Running, None, start_time()),
            observed("p2", NodeLifecycle::Stopped, None, start_time()),
        ],
    );

    fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");

    let installing = fixture
        .servers
        .find_by_id(installing.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(installing.status(), ServerStatus::Installing);
    assert_eq!(
        installing
            .observed_instance()
            .expect("observed")
            .lifecycle(),
        ObservedLifecycle::Running
    );

    let provisioning = fixture
        .servers
        .find_by_id(provisioning.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(provisioning.status(), ServerStatus::Provisioning);
    assert_eq!(
        provisioning
            .observed_instance()
            .expect("observed")
            .lifecycle(),
        ObservedLifecycle::Stopped
    );
}

#[tokio::test]
async fn drift_is_reissued_with_backoff_and_becomes_persistent() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![observed("p1", NodeLifecycle::Stopped, None, start_time())],
    );

    let first = fixture
        .service
        .apply_observed_state(fixture.node, snapshot.clone())
        .await
        .expect("the snapshot applies");
    assert_eq!(first.reissued(), 1);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 1);
    let drift = fixture
        .service
        .drift_for(server.id())
        .await
        .expect("lookup")
        .expect("drift recorded");
    assert_eq!(drift.attempts(), 1);
    assert!(!drift.is_persistent());
    assert_eq!(
        drift.next_attempt_at(),
        start_time() + jiff::SignedDuration::from_secs(DRIFT_BACKOFF_INITIAL_SECS)
    );

    fixture.clock.advance(10);
    let early = fixture
        .service
        .apply_observed_state(fixture.node, snapshot.clone())
        .await
        .expect("the snapshot applies");
    assert_eq!(early.reissued(), 0);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 1);
    assert_eq!(
        fixture
            .service
            .drift_for(server.id())
            .await
            .expect("lookup")
            .expect("drift recorded")
            .attempts(),
        1
    );

    fixture.clock.advance(20);
    let second = fixture
        .service
        .apply_observed_state(fixture.node, snapshot.clone())
        .await
        .expect("the snapshot applies");
    assert_eq!(second.reissued(), 1);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 2);

    fixture.clock.advance(60);
    let third = fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");
    assert_eq!(third.reissued(), 1);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 3);
    let drift = fixture
        .service
        .drift_for(server.id())
        .await
        .expect("lookup")
        .expect("drift recorded");
    assert_eq!(drift.attempts(), DRIFT_PERSISTENT_AFTER_ATTEMPTS);
    assert!(drift.is_persistent());

    let drifts = fixture
        .service
        .drifts(fixture.node)
        .await
        .expect("drifts listed");
    assert_eq!(drifts.len(), 1);
    assert_eq!(drifts[0].server_id(), server.id());
    assert!(drifts[0].record().is_persistent());
}

#[tokio::test]
async fn a_failed_reissue_keeps_backing_off() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![observed("p1", NodeLifecycle::Stopped, None, start_time())],
    );
    fixture.gateway.refuse("node unreachable");

    fixture
        .service
        .apply_observed_state(fixture.node, snapshot.clone())
        .await
        .expect("the snapshot applies");
    let drift = fixture
        .service
        .drift_for(server.id())
        .await
        .expect("lookup")
        .expect("drift recorded");
    assert_eq!(drift.attempts(), 1);
    assert!(
        drift
            .last_error()
            .is_some_and(|error| error.contains("node unreachable")),
        "{:?}",
        drift.last_error()
    );
    assert_eq!(
        drift.next_attempt_at(),
        start_time() + jiff::SignedDuration::from_secs(DRIFT_BACKOFF_INITIAL_SECS)
    );

    fixture.gateway.clear_refusal();
    fixture.clock.advance(DRIFT_BACKOFF_INITIAL_SECS);
    fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");
    let drift = fixture
        .service
        .drift_for(server.id())
        .await
        .expect("lookup")
        .expect("drift recorded");
    assert_eq!(drift.attempts(), 2);
    assert_eq!(drift.last_error(), None);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 1);
}

#[tokio::test]
async fn no_reissue_while_an_operation_is_in_flight() {
    let fixture = fixture().await;
    let with_operation = server_in(fixture.node, "p1", ServerStatus::Running);
    let stopping = server_in(fixture.node, "p2", ServerStatus::Running);
    fixture
        .servers
        .create(&with_operation)
        .await
        .expect("stored");
    fixture.servers.create(&stopping).await.expect("stored");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![
            observed(
                "p1",
                NodeLifecycle::Stopped,
                Some(("op-9", Some(10), Some("stopping"))),
                start_time(),
            ),
            observed("p2", NodeLifecycle::Stopping, None, start_time()),
        ],
    );

    let outcome = fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");

    assert_eq!(outcome.reissued(), 0);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 0);
    assert_eq!(power_calls(&fixture.gateway, "p2"), 0);
    assert_eq!(
        fixture
            .service
            .drift_for(with_operation.id())
            .await
            .expect("lookup"),
        None
    );
    assert_eq!(
        fixture
            .service
            .drift_for(stopping.id())
            .await
            .expect("lookup"),
        None
    );
}

#[tokio::test]
async fn orphan_instance_is_listed_and_not_adopted() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");
    let snapshot = snapshot(
        "boot-1",
        1,
        NodeHealth::Healthy,
        vec![
            observed("p1", NodeLifecycle::Running, None, start_time()),
            observed("orphan-1", NodeLifecycle::Running, None, start_time()),
        ],
    );

    let outcome = fixture
        .service
        .apply_observed_state(fixture.node, snapshot)
        .await
        .expect("the snapshot applies");
    assert_eq!(outcome.orphans(), 1);

    let orphans = fixture
        .service
        .orphans(fixture.node)
        .await
        .expect("orphans listed");
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].provider_id(), "orphan-1");
    assert_eq!(orphans[0].kind(), "container");
    assert_eq!(orphans[0].lifecycle(), ObservedLifecycle::Running);
    assert_eq!(fixture.servers.list().await.expect("lists").len(), 1);
}

#[tokio::test]
async fn missing_instance_is_flagged_after_the_node_reports_ready() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot(
                "boot-1",
                1,
                NodeHealth::degraded("providers still starting").expect("a reason"),
                Vec::new(),
            ),
        )
        .await
        .expect("the snapshot applies");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(!stored.is_missing());

    let outcome = fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-1", 2, NodeHealth::Healthy, Vec::new()),
        )
        .await
        .expect("the snapshot applies");
    assert_eq!(outcome.missing(), 1);
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(stored.is_missing());
    assert_eq!(stored.status(), ServerStatus::Running);

    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot(
                "boot-1",
                3,
                NodeHealth::Healthy,
                vec![observed("p1", NodeLifecycle::Running, None, start_time())],
            ),
        )
        .await
        .expect("the snapshot applies");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(!stored.is_missing());
}

#[tokio::test]
async fn a_report_for_another_nodes_server_is_ignored() {
    let fixture = fixture().await;
    let other_node = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture
        .nodes
        .create(&other_node)
        .await
        .expect("the node is stored");
    let foreign = server_in(other_node.id(), "shared-provider", ServerStatus::Running);
    fixture.servers.create(&foreign).await.expect("stored");

    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot(
                "boot-1",
                1,
                NodeHealth::Healthy,
                vec![observed(
                    "shared-provider",
                    NodeLifecycle::Stopped,
                    None,
                    start_time(),
                )],
            ),
        )
        .await
        .expect("the snapshot applies");

    let stored = fixture
        .servers
        .find_by_id(foreign.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert_eq!(stored.observed_instance(), None);
    assert_eq!(power_calls(&fixture.gateway, "shared-provider"), 0);
    let orphans = fixture
        .service
        .orphans(fixture.node)
        .await
        .expect("orphans listed");
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].provider_id(), "shared-provider");
}

#[tokio::test]
async fn new_boot_id_requests_a_snapshot_and_repushes_config() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Running);
    fixture.servers.create(&server).await.expect("stored");
    let instances = vec![observed("p1", NodeLifecycle::Running, None, start_time())];

    let first = fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-1", 7, NodeHealth::Healthy, instances.clone()),
        )
        .await
        .expect("the first snapshot applies");
    assert!(!first.boot_restarted());
    assert_eq!(fixture.resync.snapshots(), Vec::new());
    assert_eq!(fixture.resync.pushes(), Vec::new());

    let restart = fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-2", 1, NodeHealth::Healthy, instances),
        )
        .await
        .expect("the restart snapshot applies");
    assert!(restart.boot_restarted());
    assert!(restart.snapshot_requested());
    assert!(restart.config_pushed());
    assert_eq!(fixture.resync.snapshots(), vec![fixture.node]);
    assert_eq!(fixture.resync.pushes(), vec![fixture.node]);
}

async fn stored(fixture: &Fixture, id: ServerId) -> Server {
    fixture
        .servers
        .find_by_id(id)
        .await
        .expect("lookup")
        .expect("present")
}

async fn start_task(fixture: &Fixture, task_type: TaskType, server_id: ServerId) {
    let mut task = Task::queued(
        TaskId::new(),
        task_type,
        TaskSubject::Server(server_id),
        None,
        start_time(),
    );
    task.start(start_time()).expect("task starts");
    fixture.tasks.create(&task).await.expect("stored");
}

#[tokio::test]
async fn new_boot_id_fails_interrupted_operations_and_preserves_states() {
    let fixture = fixture().await;
    let creating = server_in(fixture.node, "p-create", ServerStatus::Provisioning);
    let installing = server_in(fixture.node, "p-install", ServerStatus::Installing);
    let mut reinstalling = server_in(fixture.node, "p-reinstall", ServerStatus::Running);
    reinstalling
        .begin_reinstall(true)
        .expect("reinstall starts");
    let restoring = server_in(fixture.node, "p-restore", ServerStatus::RestoringBackup);
    let suspended = server_in(fixture.node, "p-suspended", ServerStatus::Suspended);
    let failed = server_in(fixture.node, "p-failed", ServerStatus::Error);
    let running = server_in(fixture.node, "p-running", ServerStatus::Running);
    for server in [
        &creating,
        &installing,
        &reinstalling,
        &restoring,
        &suspended,
        &failed,
        &running,
    ] {
        fixture.servers.create(server).await.expect("stored");
    }

    let instances = vec![
        observed("p-create", NodeLifecycle::Creating, None, start_time()),
        observed("p-install", NodeLifecycle::Installing, None, start_time()),
        observed("p-reinstall", NodeLifecycle::Installing, None, start_time()),
        observed("p-restore", NodeLifecycle::Restoring, None, start_time()),
        observed("p-suspended", NodeLifecycle::Running, None, start_time()),
        observed("p-failed", NodeLifecycle::Failed, None, start_time()),
        observed("p-running", NodeLifecycle::Running, None, start_time()),
    ];
    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-1", 7, NodeHealth::Healthy, instances.clone()),
        )
        .await
        .expect("the first snapshot applies");
    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-2", 1, NodeHealth::Healthy, instances),
        )
        .await
        .expect("the restart snapshot applies");

    let creating = stored(&fixture, creating.id()).await;
    assert_eq!(creating.status(), ServerStatus::Error);
    assert_eq!(creating.error_reason(), Some(INTERRUPTED_BY_RESTART));
    let installing = stored(&fixture, installing.id()).await;
    assert_eq!(installing.status(), ServerStatus::InstallFailed);
    assert_eq!(installing.error_reason(), Some(INTERRUPTED_BY_RESTART));
    let reinstalling = stored(&fixture, reinstalling.id()).await;
    assert_eq!(reinstalling.status(), ServerStatus::ReinstallFailed);
    assert_eq!(reinstalling.error_reason(), Some(INTERRUPTED_BY_RESTART));
    let restoring = stored(&fixture, restoring.id()).await;
    assert_eq!(restoring.status(), ServerStatus::Stopped);
    assert_eq!(restoring.error_reason(), Some(INTERRUPTED_BY_RESTART));
    assert_eq!(
        stored(&fixture, suspended.id()).await.status(),
        ServerStatus::Suspended
    );
    let failed = stored(&fixture, failed.id()).await;
    assert_eq!(failed.status(), ServerStatus::Error);
    assert_eq!(failed.error_reason(), Some("boom"));
    assert_eq!(
        stored(&fixture, running.id()).await.status(),
        ServerStatus::Running
    );
}

#[tokio::test]
async fn new_boot_id_fails_interrupted_tasks_and_restore_records() {
    let fixture = fixture().await;
    let creating = server_in(fixture.node, "p-create", ServerStatus::Provisioning);
    let mut reinstalling = server_in(fixture.node, "p-reinstall", ServerStatus::Running);
    reinstalling
        .begin_reinstall(true)
        .expect("reinstall starts");
    let restoring = server_in(fixture.node, "p-restore", ServerStatus::RestoringBackup);
    for server in [&creating, &reinstalling, &restoring] {
        fixture.servers.create(server).await.expect("stored");
    }
    start_task(&fixture, TaskType::Provision, creating.id()).await;
    start_task(&fixture, TaskType::Rebuild, reinstalling.id()).await;
    start_task(&fixture, TaskType::Restore, restoring.id()).await;
    let mut restore_record = RestoreRecord::pending(
        RestoreId::new(),
        restoring.id(),
        None,
        None,
        Some("/backups/a.tar".to_owned()),
        false,
        start_time(),
    );
    restore_record.start(start_time()).expect("restore starts");
    fixture
        .restores
        .create(&restore_record)
        .await
        .expect("stored");
    let instances = vec![
        observed("p-create", NodeLifecycle::Creating, None, start_time()),
        observed("p-reinstall", NodeLifecycle::Installing, None, start_time()),
        observed("p-restore", NodeLifecycle::Restoring, None, start_time()),
    ];
    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-1", 7, NodeHealth::Healthy, instances.clone()),
        )
        .await
        .expect("the first snapshot applies");
    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot("boot-2", 1, NodeHealth::Healthy, instances),
        )
        .await
        .expect("the restart snapshot applies");

    let tasks = fixture
        .tasks
        .list(&TaskFilter::default())
        .await
        .expect("tasks listed");
    for task in tasks {
        assert_eq!(task.status(), TaskStatus::Failed, "{:?}", task.task_type());
        assert_eq!(task.error(), Some(INTERRUPTED_BY_RESTART));
    }
    let restore = fixture
        .restores
        .find_by_id(restore_record.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restore.status(), RestoreStatus::Failed);
    assert!(
        restore
            .error()
            .is_some_and(|reason| reason.contains(INTERRUPTED_BY_RESTART)),
        "{:?}",
        restore.error()
    );
}

#[tokio::test]
async fn desired_stop_is_reissued_when_the_node_reports_running() {
    let fixture = fixture().await;
    let server = server_in(fixture.node, "p1", ServerStatus::Stopped);
    fixture.servers.create(&server).await.expect("stored");

    let outcome = fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot(
                "boot-1",
                1,
                NodeHealth::Healthy,
                vec![observed("p1", NodeLifecycle::Running, None, start_time())],
            ),
        )
        .await
        .expect("the snapshot applies");
    assert_eq!(outcome.reissued(), 1);
    assert_eq!(power_calls(&fixture.gateway, "p1"), 1);
    let drift = fixture
        .service
        .drift_for(server.id())
        .await
        .expect("lookup")
        .expect("drift recorded");
    assert_eq!(drift.desired(), domain_servers::DesiredPower::Stopped);

    fixture
        .service
        .apply_observed_state(
            fixture.node,
            snapshot(
                "boot-1",
                2,
                NodeHealth::Healthy,
                vec![observed("p1", NodeLifecycle::Stopped, None, start_time())],
            ),
        )
        .await
        .expect("the snapshot applies");
    assert_eq!(
        fixture
            .service
            .drift_for(server.id())
            .await
            .expect("lookup"),
        None
    );
}
