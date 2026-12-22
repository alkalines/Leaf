//! Schedule execution: ordering, offsets, queue conflicts, online-only skips,
//! manual runs, disabled schedules, and failure semantics.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app_servers::{ScheduleRunner, Sleeper};
use async_trait::async_trait;
use domain_access::ServerPermission;
use domain_backups::fakes::RecordingScheduledBackup;
use domain_extensions::{
    ExtensionExecutor, ExtensionPointRegistry, ResolvedExtensionPoints, TaskTypeDefinition,
};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{InstanceState, Node, NodeRepository, NodeStatus};
use domain_servers::fakes::{InMemoryScheduleRepository, InMemoryServerRepository};
use domain_servers::{
    NewSchedule, NewScheduleTask, Schedule, ScheduleRepository, ScheduleTask, Server, ServerKind,
    ServerOwner, ServerRepository, ServerSpec,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, ScheduleId, ScheduleTaskId, ServerId, UserId};

const NOW: &str = "2026-12-15T10:00:00Z";

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

#[derive(Clone)]
struct RecordingSleeper {
    sleeps: Arc<Mutex<Vec<Duration>>>,
    clock: FixedClock,
}

#[async_trait]
impl Sleeper for RecordingSleeper {
    async fn sleep(&self, duration: Duration) {
        self.sleeps
            .lock()
            .expect("the sleep lock is not poisoned")
            .push(duration);
        self.clock
            .advance(i64::try_from(duration.as_secs()).unwrap_or(0));
    }
}

struct TaskSpec {
    action: &'static str,
    payload: &'static str,
    offset_seconds: u32,
    queued: bool,
    continue_on_failure: bool,
}

impl TaskSpec {
    fn new(action: &'static str, payload: &'static str) -> Self {
        Self {
            action,
            payload,
            offset_seconds: 0,
            queued: false,
            continue_on_failure: false,
        }
    }

    fn offset(mut self, seconds: u32) -> Self {
        self.offset_seconds = seconds;
        self
    }

    fn queued(mut self) -> Self {
        self.queued = true;
        self
    }

    fn continue_on_failure(mut self) -> Self {
        self.continue_on_failure = true;
        self
    }
}

struct Fixture {
    runner: ScheduleRunner,
    schedules: Arc<InMemoryScheduleRepository>,
    servers: Arc<InMemoryServerRepository>,
    nodes: Arc<InMemoryNodeRepository>,
    gateway: Arc<FakeNodeGateway>,
    backups: Arc<RecordingScheduledBackup>,
    clock: FixedClock,
    sleeps: Arc<Mutex<Vec<Duration>>>,
    node: NodeId,
    server: ServerId,
}

async fn fixture() -> Fixture {
    fixture_with_gateway(false).await
}

async fn fixture_with_gateway(refusing: bool) -> Fixture {
    let node = Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    nodes.create(&node).await.expect("the node is stored");

    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node.id(),
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("a provisioning server runs");
    let servers = Arc::new(InMemoryServerRepository::default());
    servers.create(&server).await.expect("the server is stored");

    let gateway = Arc::new(if refusing {
        FakeNodeGateway::refusing(node.id(), "node unreachable")
    } else {
        FakeNodeGateway::answering_for(node.id())
    });
    let schedules = Arc::new(InMemoryScheduleRepository::default());
    let backups = Arc::new(RecordingScheduledBackup::default());
    let clock = FixedClock::new(NOW.parse().expect("a valid instant"));
    let sleeps = Arc::new(Mutex::new(Vec::new()));
    let sleeper = Arc::new(RecordingSleeper {
        sleeps: Arc::clone(&sleeps),
        clock: clock.clone(),
    });
    let runner = ScheduleRunner::new(
        schedules.clone(),
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        backups.clone(),
        Arc::new(clock.clone()),
        sleeper,
    );

    Fixture {
        runner,
        schedules,
        servers,
        nodes,
        gateway,
        backups,
        clock,
        sleeps,
        node: node.id(),
        server: server.id(),
    }
}

impl Fixture {
    fn advance_to_due(&self) {
        // NOW is 10:00; the daily 04:00 schedule is next due 18 hours later.
        self.clock.advance(18 * 60 * 60);
    }

    async fn add_schedule(
        &self,
        active: bool,
        online_only: bool,
        tasks: Vec<TaskSpec>,
    ) -> ScheduleId {
        let schedule = Schedule::new(
            ScheduleId::new(),
            self.server,
            NewSchedule {
                name: "nightly".to_owned(),
                minute: "0".to_owned(),
                hour: "4".to_owned(),
                day_of_month: "*".to_owned(),
                month: "*".to_owned(),
                day_of_week: "*".to_owned(),
                timezone: "UTC".to_owned(),
                active,
                online_only,
            },
            self.clock.now(),
        )
        .expect("a valid schedule");
        self.schedules
            .create(&schedule)
            .await
            .expect("the schedule is stored");
        for (index, task) in tasks.into_iter().enumerate() {
            let sequence = u32::try_from(index + 1).expect("a small task list");
            let built = ScheduleTask::new(
                ScheduleTaskId::new(),
                NewScheduleTask {
                    schedule_id: schedule.id(),
                    action: task.action.to_owned(),
                    payload: task.payload.to_owned(),
                    sequence,
                    offset_seconds: task.offset_seconds,
                    queued: task.queued,
                    continue_on_failure: task.continue_on_failure,
                },
            )
            .expect("a valid task");
            self.schedules
                .create_task(&built)
                .await
                .expect("the task is stored");
        }
        schedule.id()
    }

    async fn stored_schedule(&self, id: ScheduleId) -> Schedule {
        self.schedules
            .find_by_id(id)
            .await
            .expect("lookup succeeds")
            .expect("the schedule exists")
    }

    fn sleeps(&self) -> Vec<Duration> {
        self.sleeps
            .lock()
            .expect("the sleep lock is not poisoned")
            .clone()
    }
    async fn record_reported_state(&self, state: InstanceState) {
        let mut node = self
            .nodes
            .find_by_id(self.node)
            .await
            .expect("lookup succeeds")
            .expect("the node exists");
        node.record_snapshot(domain_nodes::StatusSnapshot {
            instances: vec![domain_nodes::ReportedInstance {
                provider_id: "fake-container".to_owned(),
                kind: "container".to_owned(),
                state,
                uptime_seconds: 0,
                rx_bytes: 0,
                tx_bytes: 0,
            }],
            ..domain_nodes::StatusSnapshot::default()
        });
        self.nodes.update(&node).await.expect("the node updates");
    }
}

#[tokio::test]
async fn scheduled_tasks_run_in_order_with_offsets() {
    let fixture = fixture().await;
    let id = fixture
        .add_schedule(
            true,
            false,
            vec![
                TaskSpec::new("power", "restart").queued(),
                TaskSpec::new("command", "say hi").offset(60),
            ],
        )
        .await;
    fixture.advance_to_due();

    fixture.runner.run_due().await.expect("the schedule runs");

    assert_eq!(
        fixture.gateway.calls(),
        vec![
            "power:fake-container:Restart".to_owned(),
            "exec fake-container sh -c say hi".to_owned(),
        ],
        "the restart runs first and the command after its offset"
    );
    assert_eq!(
        fixture.sleeps(),
        vec![Duration::from_secs(60)],
        "the command waits for its offset"
    );
    let stored = fixture.stored_schedule(id).await;
    assert!(
        !stored.is_processing(),
        "the schedule is not left processing"
    );
    assert_eq!(
        stored.next_run_at().to_string(),
        "2026-12-17T04:00:00Z",
        "the next run advances"
    );
}

#[tokio::test]
async fn online_only_schedule_skips_when_server_is_stopped() {
    let fixture = fixture().await;
    fixture.record_reported_state(InstanceState::Stopped).await;
    let id = fixture
        .add_schedule(true, true, vec![TaskSpec::new("power", "restart")])
        .await;
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the schedule is skipped");

    assert!(
        fixture.gateway.calls().is_empty(),
        "no task runs while the server is stopped"
    );
    let stored = fixture.stored_schedule(id).await;
    assert!(
        !stored.is_processing(),
        "the schedule is not left processing"
    );
    assert_eq!(stored.next_run_at().to_string(), "2026-12-17T04:00:00Z");
}

#[tokio::test]
async fn online_only_schedule_skips_when_snapshot_has_no_instance() {
    let fixture = fixture_with_gateway(true).await;
    let id = fixture
        .add_schedule(true, true, vec![TaskSpec::new("power", "restart")])
        .await;
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the schedule is skipped");

    assert!(
        fixture.gateway.calls().is_empty(),
        "no task runs when the snapshot does not report the instance"
    );
    assert!(!fixture.stored_schedule(id).await.is_processing());
}

#[tokio::test]
async fn online_only_schedule_follows_reported_snapshot_without_reading_state() {
    let fixture = fixture().await;
    fixture.record_reported_state(InstanceState::Starting).await;
    let id = fixture
        .add_schedule(true, true, vec![TaskSpec::new("power", "restart")])
        .await;
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the schedule is skipped");

    assert!(
        fixture.gateway.calls().is_empty(),
        "the runner does not read the instance state on demand, got {:?}",
        fixture.gateway.calls()
    );
    assert!(!fixture.stored_schedule(id).await.is_processing());

    fixture.record_reported_state(InstanceState::Running).await;
    fixture
        .runner
        .run(id)
        .await
        .expect("the schedule runs from the snapshot state");
    assert_eq!(
        fixture.gateway.calls(),
        vec!["power:fake-container:Restart".to_owned()],
        "the running snapshot lets the task run without a state read"
    );
}

#[tokio::test]
async fn manual_run_executes_an_inactive_schedule() {
    let fixture = fixture().await;
    let id = fixture
        .add_schedule(false, false, vec![TaskSpec::new("command", "echo manual")])
        .await;

    fixture
        .runner
        .run(id)
        .await
        .expect("the manual run executes");

    assert_eq!(
        fixture.gateway.calls(),
        vec!["exec fake-container sh -c echo manual".to_owned()],
        "the inactive schedule's tasks execute"
    );
    let stored = fixture.stored_schedule(id).await;
    assert!(!stored.is_processing());
    assert_eq!(
        stored.next_run_at().to_string(),
        "2026-12-16T04:00:00Z",
        "a manual run leaves the next run time alone"
    );
}

#[tokio::test]
async fn disabled_schedule_does_not_run_at_next_run_time() {
    let fixture = fixture().await;
    let id = fixture
        .add_schedule(false, false, vec![TaskSpec::new("power", "restart")])
        .await;
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the schedule is skipped");

    assert!(
        fixture.gateway.calls().is_empty(),
        "an inactive schedule runs no tasks"
    );
    let stored = fixture.stored_schedule(id).await;
    assert!(!stored.is_processing());
    assert_eq!(
        stored.next_run_at().to_string(),
        "2026-12-17T04:00:00Z",
        "the next run advances past the skipped slot"
    );
}

#[tokio::test]
async fn failed_task_stops_schedule() {
    let fixture = fixture().await;
    fixture.gateway.set_exec_exit_code(1);
    let id = fixture
        .add_schedule(
            true,
            false,
            vec![
                TaskSpec::new("command", "false"),
                TaskSpec::new("power", "restart"),
            ],
        )
        .await;
    fixture.advance_to_due();

    fixture.runner.run_due().await.expect("the schedule stops");

    assert_eq!(
        fixture.gateway.calls(),
        vec!["exec fake-container sh -c false".to_owned()],
        "the later task does not run"
    );
    assert!(
        !fixture.stored_schedule(id).await.is_processing(),
        "the schedule ends processing"
    );
}

#[tokio::test]
async fn continue_on_failure_runs_next_task() {
    let fixture = fixture().await;
    fixture.backups.fail("node unreachable");
    let id = fixture
        .add_schedule(
            true,
            false,
            vec![
                TaskSpec::new("backup", "").continue_on_failure(),
                TaskSpec::new("power", "restart"),
            ],
        )
        .await;
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the schedule continues");

    assert_eq!(
        fixture.gateway.calls(),
        vec!["power:fake-container:Restart".to_owned()],
        "the next task runs after the allowed failure"
    );
    assert!(!fixture.stored_schedule(id).await.is_processing());
}

#[tokio::test]
async fn conflict_state_ends_schedule() {
    for case in ["suspended", "installing", "transferring", "maintenance"] {
        let fixture = fixture().await;
        match case {
            "suspended" => {
                let mut server = fixture
                    .servers
                    .find_by_id(fixture.server)
                    .await
                    .expect("lookup succeeds")
                    .expect("the server exists");
                server.suspend().expect("the server suspends");
                fixture
                    .servers
                    .update(&server)
                    .await
                    .expect("the server updates");
            }
            "installing" => {
                let mut server = fixture
                    .servers
                    .find_by_id(fixture.server)
                    .await
                    .expect("lookup succeeds")
                    .expect("the server exists");
                server.start_install().expect("the server installs");
                fixture
                    .servers
                    .update(&server)
                    .await
                    .expect("the server updates");
            }
            "transferring" => {
                let mut server = fixture
                    .servers
                    .find_by_id(fixture.server)
                    .await
                    .expect("lookup succeeds")
                    .expect("the server exists");
                server
                    .begin_migrate(NodeId::new())
                    .expect("the server transfers");
                fixture
                    .servers
                    .update(&server)
                    .await
                    .expect("the server updates");
            }
            "maintenance" => {
                let mut node = fixture
                    .nodes
                    .find_by_id(fixture.node)
                    .await
                    .expect("lookup succeeds")
                    .expect("the node exists");
                node.set_status(NodeStatus::Maintenance);
                fixture.nodes.update(&node).await.expect("the node updates");
            }
            _ => unreachable!("the case list is closed"),
        }

        let id = fixture
            .add_schedule(
                true,
                false,
                vec![
                    TaskSpec::new("power", "restart").queued(),
                    TaskSpec::new("command", "after"),
                ],
            )
            .await;
        fixture.advance_to_due();

        fixture.runner.run_due().await.expect("the schedule ends");

        let calls = fixture.gateway.calls();
        assert!(
            calls
                .iter()
                .all(|call| !call.starts_with("power:") && !call.starts_with("exec ")),
            "{case}: the queued task is not executed, got {calls:?}"
        );
        assert!(
            !fixture.stored_schedule(id).await.is_processing(),
            "{case}: the schedule ends processing"
        );
    }
}

#[tokio::test]
async fn schedule_already_processing_is_skipped() {
    let fixture = fixture().await;
    let id = fixture
        .add_schedule(true, false, vec![TaskSpec::new("power", "restart")])
        .await;
    let mut schedule = fixture.stored_schedule(id).await;
    schedule
        .begin_processing()
        .expect("the schedule is claimed");
    fixture
        .schedules
        .update(&schedule)
        .await
        .expect("the claim is stored");
    fixture.advance_to_due();

    fixture
        .runner
        .run_due()
        .await
        .expect("the due schedule is skipped");
    assert!(
        fixture.gateway.calls().is_empty(),
        "no second run starts while processing"
    );
    assert!(
        fixture.stored_schedule(id).await.is_processing(),
        "the in-flight run keeps the schedule"
    );

    fixture
        .runner
        .run(id)
        .await
        .expect("the manual run is skipped");
    assert!(
        fixture.gateway.calls().is_empty(),
        "a manual run does not overlap a processing schedule"
    );
}

#[tokio::test]
async fn file_and_backup_tasks_run_on_the_node() {
    let fixture = fixture().await;
    let id = fixture
        .add_schedule(
            true,
            false,
            vec![
                TaskSpec::new("delete_files", "/tmp/a\n/tmp/b"),
                TaskSpec::new("backup", ""),
            ],
        )
        .await;
    fixture.advance_to_due();
    fixture
        .gateway
        .seed_file("fake-container", "/tmp/a", b"a", "644");
    fixture
        .gateway
        .seed_file("fake-container", "/tmp/b", b"b", "644");

    fixture.runner.run_due().await.expect("the schedule runs");

    assert_eq!(
        fixture.gateway.calls(),
        vec!["delete_files fake-container /tmp/a,/tmp/b".to_owned()],
        "the files task reaches the node"
    );
    assert_eq!(
        fixture.backups.servers(),
        vec![fixture.server],
        "the backup task runs for the server"
    );
    assert!(!fixture.stored_schedule(id).await.is_processing());
}

#[derive(Default)]
struct RecordingExtensionExecutor {
    calls: Mutex<Vec<(String, String, String)>>,
    fail: bool,
}

impl ExtensionExecutor for RecordingExtensionExecutor {
    fn execute_task(
        &self,
        extension: &str,
        action: &str,
        payload: &str,
    ) -> Result<(), DomainError> {
        self.calls.lock().expect("lock").push((
            extension.to_owned(),
            action.to_owned(),
            payload.to_owned(),
        ));
        if self.fail {
            Err(DomainError::unavailable("extension failed"))
        } else {
            Ok(())
        }
    }

    fn execute_background_task(&self, _extension: &str, _name: &str) -> Result<(), DomainError> {
        Ok(())
    }
}

fn audit_registry() -> Arc<ExtensionPointRegistry> {
    let registry = Arc::new(ExtensionPointRegistry::new());
    registry
        .register(
            "audit",
            ResolvedExtensionPoints {
                task_types: vec![TaskTypeDefinition {
                    action: "audit_flush".into(),
                    permission: ServerPermission::StartupUpdate,
                }],
                ..ResolvedExtensionPoints::default()
            },
        )
        .expect("points register");
    registry
}

fn runner_with_extensions(
    fixture: &Fixture,
    registry: Arc<ExtensionPointRegistry>,
    executor: Arc<RecordingExtensionExecutor>,
) -> ScheduleRunner {
    ScheduleRunner::new(
        fixture.schedules.clone(),
        fixture.servers.clone(),
        fixture.nodes.clone(),
        fixture.gateway.clone(),
        fixture.backups.clone(),
        Arc::new(fixture.clock.clone()),
        Arc::new(RecordingSleeper {
            sleeps: Arc::clone(&fixture.sleeps),
            clock: fixture.clock.clone(),
        }),
    )
    .with_extensions(registry, executor)
}

#[tokio::test]
async fn extension_task_types_dispatch_to_the_extension() {
    let fixture = fixture().await;
    let executor = Arc::new(RecordingExtensionExecutor::default());
    let runner = runner_with_extensions(&fixture, audit_registry(), executor.clone());
    fixture
        .add_schedule(true, false, vec![TaskSpec::new("audit_flush", "now")])
        .await;
    fixture.advance_to_due();

    runner.run_due().await.expect("the schedule runs");

    assert_eq!(
        executor.calls.lock().expect("lock").clone(),
        vec![(
            "audit".to_owned(),
            "audit_flush".to_owned(),
            "now".to_owned()
        )]
    );
}

#[tokio::test]
async fn failed_extension_task_stops_the_schedule_unless_continuing() {
    let fixture = fixture().await;
    let executor = Arc::new(RecordingExtensionExecutor {
        fail: true,
        ..RecordingExtensionExecutor::default()
    });
    let runner = runner_with_extensions(&fixture, audit_registry(), executor.clone());
    let id = fixture
        .add_schedule(
            true,
            false,
            vec![
                TaskSpec::new("audit_flush", "now"),
                TaskSpec::new("power", "start"),
            ],
        )
        .await;
    fixture.advance_to_due();

    runner.run_due().await.expect("the schedule runs");

    assert_eq!(executor.calls.lock().expect("lock").len(), 1);
    assert!(
        fixture.gateway.calls().is_empty(),
        "the later power task does not run after a failed task"
    );
    assert!(!fixture.stored_schedule(id).await.is_processing());
}
