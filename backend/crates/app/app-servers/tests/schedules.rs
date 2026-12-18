//! Schedule use cases: validation, next-run computation, permissions, and
//! activity records.

use std::sync::Arc;

use app_operations::ActivityService;
use app_servers::{Actor, NewTask, ScheduleService, TaskTypeRegistry};
use domain_access::{PermissionSet, ServerAccess, ServerPermission, ServerPermissionSet};
use domain_operations::ActivityFilter;
use domain_operations::fakes::InMemoryActivityRepository;
use domain_servers::fakes::{InMemoryScheduleRepository, InMemoryServerRepository};
use domain_servers::{
    FeatureLimits, NewSchedule, NewScheduleTask, Schedule, ScheduleChanges, ScheduleTask,
    ScheduleTaskChanges, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, ScheduleTaskId, ServerId, UserId};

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

struct Fixture {
    service: ScheduleService,
    servers: Arc<InMemoryServerRepository>,
    activity: Arc<ActivityService>,
    owner: UserId,
    server: ServerId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    fixture_with_limit(10).await
}

async fn fixture_with_limit(limit: u32) -> Fixture {
    let node = NodeId::new();
    let owner = UserId::new();
    let servers = Arc::new(InMemoryServerRepository::default());
    let server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    servers.create(&server).await.expect("the server is stored");

    let clock = Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));
    let activity = Arc::new(ActivityService::new(
        Arc::new(InMemoryActivityRepository::default()),
        clock.clone(),
    ));
    let service = ScheduleService::new(
        Arc::new(InMemoryScheduleRepository::default()),
        servers.clone(),
        activity.clone(),
        clock,
    )
    .with_task_limit(limit);

    Fixture {
        service,
        servers,
        activity,
        owner,
        server: server.id(),
        node,
    }
}

fn owner_actor(fixture: &Fixture) -> Actor {
    Actor {
        user_id: fixture.owner,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: Some(ServerAccess::new(
            fixture.owner,
            PermissionSet::empty(),
            None,
            Some(fixture.owner),
            fixture.node,
            None,
        )),
    }
}

fn subuser_actor(fixture: &Fixture, user: UserId, permissions: &[ServerPermission]) -> Actor {
    Actor {
        user_id: user,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: Some(ServerAccess::new(
            user,
            PermissionSet::empty(),
            None,
            Some(fixture.owner),
            fixture.node,
            Some(ServerPermissionSet::new(permissions.iter().copied())),
        )),
    }
}

fn stranger_actor(fixture: &Fixture) -> Actor {
    let user = UserId::new();
    Actor {
        user_id: user,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: Some(ServerAccess::new(
            user,
            PermissionSet::empty(),
            None,
            Some(fixture.owner),
            fixture.node,
            None,
        )),
    }
}

fn daily(name: &str, hour: &str, timezone: &str) -> NewSchedule {
    NewSchedule {
        name: name.to_owned(),
        minute: "0".to_owned(),
        hour: hour.to_owned(),
        day_of_month: "*".to_owned(),
        month: "*".to_owned(),
        day_of_week: "*".to_owned(),
        timezone: timezone.to_owned(),
        active: true,
        online_only: false,
    }
}

fn task(schedule: &Schedule) -> ScheduleTask {
    ScheduleTask::new(
        ScheduleTaskId::new(),
        NewScheduleTask {
            schedule_id: schedule.id(),
            action: "power".to_owned(),
            payload: "restart".to_owned(),
            sequence: 1,
            offset_seconds: 60,
            queued: false,
            continue_on_failure: false,
        },
    )
    .expect("a valid task")
}

#[tokio::test]
async fn owner_creates_lists_updates_and_deletes_with_activity() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);

    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("the owner creates a schedule");
    assert_eq!(
        created.schedule.next_run_at().to_string(),
        "2026-12-16T04:00:00Z"
    );
    assert_eq!(created.tasks.len(), 0);

    let listed = fixture
        .service
        .list(&actor, fixture.server)
        .await
        .expect("the owner lists schedules");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].schedule.id(), created.schedule.id());

    let updated = fixture
        .service
        .update(
            &actor,
            fixture.server,
            created.schedule.id(),
            ScheduleChanges {
                hour: Some("6".to_owned()),
                online_only: Some(true),
                ..ScheduleChanges::default()
            },
        )
        .await
        .expect("the owner updates the schedule");
    assert_eq!(
        updated.schedule.next_run_at().to_string(),
        "2026-12-16T06:00:00Z"
    );
    assert!(updated.schedule.is_online_only());

    fixture
        .service
        .schedules()
        .create_task(&task(&updated.schedule))
        .await
        .expect("a task is stored");
    let with_task = fixture
        .service
        .get(&actor, fixture.server, created.schedule.id())
        .await
        .expect("the owner reads the schedule");
    assert_eq!(with_task.tasks.len(), 1);
    assert_eq!(with_task.tasks[0].action(), "power");

    fixture
        .service
        .delete(&actor, fixture.server, created.schedule.id())
        .await
        .expect("the owner deletes the schedule");
    assert_eq!(
        fixture
            .service
            .list(&actor, fixture.server)
            .await
            .expect("listing succeeds")
            .len(),
        0
    );
    assert!(
        fixture
            .service
            .schedules()
            .list_tasks(created.schedule.id())
            .await
            .expect("listing tasks succeeds")
            .is_empty(),
        "deleting a schedule removes its tasks"
    );

    let records = fixture
        .activity
        .list(&ActivityFilter {
            subject: Some(domain_operations::ActivitySubject::server(fixture.server)),
            ..ActivityFilter::default()
        })
        .await
        .expect("activity lists");
    for event in [
        "server:schedule.create",
        "server:schedule.update",
        "server:schedule.delete",
    ] {
        let record = records
            .iter()
            .find(|record| record.event() == event)
            .unwrap_or_else(|| panic!("a {event} record"));
        assert_eq!(record.actor(), Some(fixture.owner));
        assert_eq!(
            record.properties()["schedule"],
            created.schedule.id().to_string()
        );
    }
}

#[tokio::test]
async fn invalid_cron_is_rejected_without_saving() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let mut new = daily("daily", "4", "UTC");
    new.minute = "61".to_owned();

    let error = fixture
        .service
        .create(&actor, fixture.server, new)
        .await
        .expect_err("an invalid minute is rejected");

    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "minute",
                ..
            }
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        fixture
            .service
            .list(&actor, fixture.server)
            .await
            .expect("listing succeeds")
            .is_empty(),
        "nothing is saved for a rejected schedule"
    );
}

#[tokio::test]
async fn next_run_uses_the_schedule_time_zone() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);

    let created = fixture
        .service
        .create(
            &actor,
            fixture.server,
            daily("daily", "4", "America/New_York"),
        )
        .await
        .expect("a valid schedule");

    assert_eq!(created.schedule.timezone(), "America/New_York");
    assert_eq!(
        created.schedule.next_run_at().to_string(),
        "2026-12-16T09:00:00Z"
    );
}

#[tokio::test]
async fn subuser_permissions_are_enforced() {
    let fixture = fixture().await;
    let owner = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&owner, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("the owner creates a schedule");

    let reader = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleRead]);
    assert_eq!(
        fixture
            .service
            .list(&reader, fixture.server)
            .await
            .expect("a schedule reader lists")
            .len(),
        1
    );
    assert!(
        matches!(
            fixture
                .service
                .create(&reader, fixture.server, daily("other", "4", "UTC"))
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule reader cannot create"
    );
    assert!(
        matches!(
            fixture
                .service
                .delete(&reader, fixture.server, created.schedule.id())
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule reader cannot delete"
    );

    let creator = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleCreate]);
    fixture
        .service
        .create(&creator, fixture.server, daily("second", "4", "UTC"))
        .await
        .expect("a schedule creator creates");
    assert!(
        matches!(
            fixture
                .service
                .update(
                    &creator,
                    fixture.server,
                    created.schedule.id(),
                    ScheduleChanges {
                        name: Some("renamed".to_owned()),
                        ..ScheduleChanges::default()
                    },
                )
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule creator cannot update"
    );

    let stranger = stranger_actor(&fixture);
    assert!(
        matches!(
            fixture.service.list(&stranger, fixture.server).await,
            Err(DomainError::NotFound { .. })
        ),
        "a stranger cannot see the server's schedules"
    );
    assert!(
        matches!(
            fixture
                .service
                .create(&stranger, fixture.server, daily("third", "4", "UTC"))
                .await,
            Err(DomainError::NotFound { .. })
        ),
        "a stranger cannot create a schedule on the server"
    );
}

#[tokio::test]
async fn a_schedule_is_scoped_to_its_server() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");

    let other = Server::new(
        ServerId::new(),
        ServerOwner::User(fixture.owner),
        fixture.node,
        "other".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    fixture
        .servers
        .create(&other)
        .await
        .expect("the other server is stored");

    assert!(
        matches!(
            fixture
                .service
                .get(&actor, other.id(), created.schedule.id())
                .await,
            Err(DomainError::NotFound { .. })
        ),
        "a schedule is not visible through another server"
    );
    assert_eq!(
        fixture
            .service
            .list(&actor, other.id())
            .await
            .expect("listing succeeds")
            .len(),
        0
    );
}

fn new_task(action: &str, payload: &str, sequence: Option<u32>, offset_seconds: u32) -> NewTask {
    NewTask {
        action: action.to_owned(),
        payload: payload.to_owned(),
        sequence,
        offset_seconds,
        queued: false,
        continue_on_failure: false,
    }
}

async fn set_backup_limit(fixture: &Fixture, limit: u32) {
    let mut server = fixture
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("the fixture server exists");
    server.set_feature_limits(FeatureLimits::new(0, 0, limit));
    fixture.servers.update(&server).await.expect("updates");
}

#[tokio::test]
async fn owner_adds_a_power_task_at_offset_60() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");

    let task = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            new_task("power", "restart", None, 60),
        )
        .await
        .expect("the owner adds a task");

    assert_eq!(task.action(), "power");
    assert_eq!(task.payload(), "restart");
    assert_eq!(task.sequence(), 1);
    assert_eq!(task.offset_seconds(), 60);

    let entry = fixture
        .service
        .get(&actor, fixture.server, created.schedule.id())
        .await
        .expect("the schedule reads");
    assert_eq!(entry.tasks.len(), 1);
    assert_eq!(entry.tasks[0], task);
}

#[tokio::test]
async fn offset_above_the_maximum_is_rejected() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");

    let error = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            new_task("power", "restart", None, 901),
        )
        .await
        .expect_err("an offset above 900 is rejected");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "offset",
                ..
            }
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        fixture
            .service
            .get(&actor, fixture.server, created.schedule.id())
            .await
            .expect("the schedule reads")
            .tasks
            .is_empty(),
        "a rejected task is not saved"
    );

    let task = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            new_task("power", "restart", None, 900),
        )
        .await
        .expect("the boundary offset is accepted");
    let error = fixture
        .service
        .update_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            task.id(),
            ScheduleTaskChanges {
                offset_seconds: Some(901),
                ..ScheduleTaskChanges::default()
            },
        )
        .await
        .expect_err("an updated offset above 900 is rejected");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "offset",
            ..
        }
    ));
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario checks the permission for every built-in task action"
)]
#[tokio::test]
async fn task_action_permissions_follow_the_action() {
    let fixture = fixture().await;
    let owner = owner_actor(&fixture);
    set_backup_limit(&fixture, 1).await;
    let created = fixture
        .service
        .create(&owner, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();

    let updater = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleUpdate]);
    for (action, payload) in [
        ("command", "say hi"),
        ("power", "start"),
        ("delete_files", "/tmp/a"),
        ("backup", ""),
    ] {
        let error = fixture
            .service
            .create_task(
                &updater,
                fixture.server,
                schedule,
                new_task(action, payload, None, 0),
            )
            .await
            .expect_err("an action without its permission is refused");
        assert!(
            matches!(error, DomainError::Forbidden),
            "{action}: {error:?}"
        );
    }
    assert_eq!(
        fixture
            .service
            .get(&owner, fixture.server, schedule)
            .await
            .expect("reads")
            .tasks
            .len(),
        0
    );

    let console = subuser_actor(
        &fixture,
        UserId::new(),
        &[
            ServerPermission::ScheduleUpdate,
            ServerPermission::ControlConsole,
        ],
    );
    let command = fixture
        .service
        .create_task(
            &console,
            fixture.server,
            schedule,
            new_task("command", "say hi", None, 0),
        )
        .await
        .expect("a console holder adds a command task");
    assert_eq!(command.action(), "command");

    let starter = subuser_actor(
        &fixture,
        UserId::new(),
        &[
            ServerPermission::ScheduleUpdate,
            ServerPermission::ControlStart,
        ],
    );
    fixture
        .service
        .create_task(
            &starter,
            fixture.server,
            schedule,
            new_task("power", "start", None, 0),
        )
        .await
        .expect("a start holder adds a start task");
    for signal in ["stop", "restart", "kill"] {
        let error = fixture
            .service
            .create_task(
                &starter,
                fixture.server,
                schedule,
                new_task("power", signal, None, 0),
            )
            .await
            .expect_err("another power signal is refused");
        assert!(
            matches!(error, DomainError::Forbidden),
            "{signal}: {error:?}"
        );
    }

    let file_deleter = subuser_actor(
        &fixture,
        UserId::new(),
        &[
            ServerPermission::ScheduleUpdate,
            ServerPermission::FileDelete,
        ],
    );
    fixture
        .service
        .create_task(
            &file_deleter,
            fixture.server,
            schedule,
            new_task("delete_files", "/tmp/a", None, 0),
        )
        .await
        .expect("a file deleter adds a delete_files task");

    let backuper = subuser_actor(
        &fixture,
        UserId::new(),
        &[
            ServerPermission::ScheduleUpdate,
            ServerPermission::BackupCreate,
        ],
    );
    fixture
        .service
        .create_task(
            &backuper,
            fixture.server,
            schedule,
            new_task("backup", "", None, 0),
        )
        .await
        .expect("a backup creator adds a backup task");

    let error = fixture
        .service
        .update_task(
            &starter,
            fixture.server,
            schedule,
            command.id(),
            ScheduleTaskChanges {
                action: Some("command".to_owned()),
                payload: Some("op attacker".to_owned()),
                ..ScheduleTaskChanges::default()
            },
        )
        .await
        .expect_err("an update to an action without permission is refused");
    assert!(matches!(error, DomainError::Forbidden));
    let entry = fixture
        .service
        .get(&owner, fixture.server, schedule)
        .await
        .expect("reads");
    assert_eq!(
        entry
            .tasks
            .iter()
            .find(|task| task.id() == command.id())
            .expect("the task")
            .action(),
        "command"
    );
}

#[tokio::test]
async fn task_limit_is_enforced() {
    let fixture = fixture_with_limit(2).await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();
    for payload in ["start", "stop"] {
        fixture
            .service
            .create_task(
                &actor,
                fixture.server,
                schedule,
                new_task("power", payload, None, 0),
            )
            .await
            .expect("a task within the limit");
    }
    let error = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("power", "restart", None, 0),
        )
        .await
        .expect_err("the task limit is enforced");
    assert!(
        matches!(error, DomainError::Validation { field: "tasks", .. }),
        "unexpected error: {error:?}"
    );
    assert_eq!(
        fixture
            .service
            .get(&actor, fixture.server, schedule)
            .await
            .expect("reads")
            .tasks
            .len(),
        2
    );
}

#[tokio::test]
async fn backup_task_is_refused_when_the_backup_limit_is_zero() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();

    let error = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("backup", "", None, 0),
        )
        .await
        .expect_err("a backup task is refused at zero limit");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "action",
                ..
            }
        ),
        "unexpected error: {error:?}"
    );

    set_backup_limit(&fixture, 1).await;
    fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("backup", "", None, 0),
        )
        .await
        .expect("a backup task is accepted with a positive limit");
}

#[tokio::test]
async fn deleting_the_middle_task_shifts_later_tasks_down() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();
    let first = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("power", "start", None, 0),
        )
        .await
        .expect("first");
    let middle = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("command", "say hi", None, 0),
        )
        .await
        .expect("middle");
    let last = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("delete_files", "/tmp/a", None, 0),
        )
        .await
        .expect("last");
    assert_eq!(
        (first.sequence(), middle.sequence(), last.sequence()),
        (1, 2, 3)
    );

    fixture
        .service
        .delete_task(&actor, fixture.server, schedule, middle.id())
        .await
        .expect("the middle task deletes");

    let tasks = fixture
        .service
        .get(&actor, fixture.server, schedule)
        .await
        .expect("reads")
        .tasks;
    let sequences: Vec<u32> = tasks.iter().map(ScheduleTask::sequence).collect();
    let actions: Vec<&str> = tasks.iter().map(ScheduleTask::action).collect();
    assert_eq!(sequences, vec![1, 2]);
    assert_eq!(actions, vec!["power", "delete_files"]);
    assert_eq!(tasks[0].id(), first.id());
    assert_eq!(tasks[1].id(), last.id());
}

#[tokio::test]
async fn unknown_task_action_is_rejected() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let error = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            new_task("explode", "", None, 0),
        )
        .await
        .expect_err("an unregistered action is rejected");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "action",
                ..
            }
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(
        fixture
            .service
            .get(&actor, fixture.server, created.schedule.id())
            .await
            .expect("reads")
            .tasks
            .len(),
        0
    );
}

#[tokio::test]
async fn an_extension_registers_another_task_action() {
    let fixture = fixture().await;
    let mut registry = TaskTypeRegistry::builtin();
    registry
        .register("custom", ServerPermission::StartupUpdate)
        .expect("a named action registers");
    let service = ScheduleService::new(
        Arc::new(InMemoryScheduleRepository::default()),
        fixture.servers.clone(),
        fixture.activity.clone(),
        Arc::new(FixedClock::new(NOW.parse().expect("a valid instant"))),
    )
    .with_task_types(registry);
    let actor = owner_actor(&fixture);
    let created = service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");

    let task = service
        .create_task(
            &actor,
            fixture.server,
            created.schedule.id(),
            new_task("custom", "value", None, 0),
        )
        .await
        .expect("a registered extension action is accepted");
    assert_eq!(task.action(), "custom");

    let subuser = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleUpdate]);
    let error = service
        .create_task(
            &subuser,
            fixture.server,
            created.schedule.id(),
            new_task("custom", "value", None, 0),
        )
        .await
        .expect_err("the registered permission is required");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn inserting_and_reordering_tasks_keeps_sequences_contiguous() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();
    let first = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("power", "start", None, 0),
        )
        .await
        .expect("first");
    let second = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("power", "stop", None, 0),
        )
        .await
        .expect("second");

    let inserted = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("command", "say hi", Some(2), 10),
        )
        .await
        .expect("a task inserted in the middle");
    assert_eq!(inserted.sequence(), 2);

    let entry = fixture
        .service
        .get(&actor, fixture.server, schedule)
        .await
        .expect("reads");
    let ordered: Vec<(u32, &str)> = entry
        .tasks
        .iter()
        .map(|task| (task.sequence(), task.action()))
        .collect();
    assert_eq!(ordered, vec![(1, "power"), (2, "command"), (3, "power")]);

    let moved = fixture
        .service
        .update_task(
            &actor,
            fixture.server,
            schedule,
            second.id(),
            ScheduleTaskChanges {
                sequence: Some(1),
                payload: Some("restart".to_owned()),
                offset_seconds: Some(30),
                queued: Some(true),
                continue_on_failure: Some(true),
                ..ScheduleTaskChanges::default()
            },
        )
        .await
        .expect("the second task moves to the front");
    assert_eq!(moved.sequence(), 1);
    assert_eq!(moved.payload(), "restart");
    assert_eq!(moved.offset_seconds(), 30);
    assert!(moved.is_queued());
    assert!(moved.continue_on_failure());

    let entry = fixture
        .service
        .get(&actor, fixture.server, schedule)
        .await
        .expect("reads");
    let ids: Vec<_> = entry.tasks.iter().map(ScheduleTask::id).collect();
    assert_eq!(ids, vec![second.id(), first.id(), inserted.id()]);
    let sequences: Vec<u32> = entry.tasks.iter().map(ScheduleTask::sequence).collect();
    assert_eq!(sequences, vec![1, 2, 3]);
}

#[tokio::test]
async fn task_changes_record_activity_events() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&actor, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();
    let task = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            schedule,
            new_task("power", "start", None, 0),
        )
        .await
        .expect("created");
    fixture
        .service
        .update_task(
            &actor,
            fixture.server,
            schedule,
            task.id(),
            ScheduleTaskChanges {
                payload: Some("restart".to_owned()),
                ..ScheduleTaskChanges::default()
            },
        )
        .await
        .expect("updated");
    fixture
        .service
        .delete_task(&actor, fixture.server, schedule, task.id())
        .await
        .expect("deleted");

    let records = fixture
        .activity
        .list(&ActivityFilter {
            subject: Some(domain_operations::ActivitySubject::server(fixture.server)),
            ..ActivityFilter::default()
        })
        .await
        .expect("activity lists");
    for event in [
        "server:schedule.task.create",
        "server:schedule.task.update",
        "server:schedule.task.delete",
    ] {
        let record = records
            .iter()
            .find(|record| record.event() == event)
            .unwrap_or_else(|| panic!("a {event} record"));
        assert_eq!(record.actor(), Some(fixture.owner));
        assert_eq!(record.properties()["schedule"], schedule.to_string());
        assert_eq!(record.properties()["task"], task.id().to_string());
        assert_eq!(record.properties()["action"], "power");
    }
}

#[tokio::test]
async fn tasks_are_scoped_to_their_schedule() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let first = fixture
        .service
        .create(&actor, fixture.server, daily("first", "4", "UTC"))
        .await
        .expect("first schedule");
    let second = fixture
        .service
        .create(&actor, fixture.server, daily("second", "4", "UTC"))
        .await
        .expect("second schedule");
    let task = fixture
        .service
        .create_task(
            &actor,
            fixture.server,
            first.schedule.id(),
            new_task("power", "start", None, 0),
        )
        .await
        .expect("a task");

    let error = fixture
        .service
        .update_task(
            &actor,
            fixture.server,
            second.schedule.id(),
            task.id(),
            ScheduleTaskChanges::default(),
        )
        .await
        .expect_err("a task is not visible through another schedule");
    assert!(matches!(error, DomainError::NotFound { .. }));
    let error = fixture
        .service
        .delete_task(&actor, fixture.server, second.schedule.id(), task.id())
        .await
        .expect_err("a task is not deletable through another schedule");
    assert!(matches!(error, DomainError::NotFound { .. }));
    assert_eq!(
        fixture
            .service
            .get(&actor, fixture.server, first.schedule.id())
            .await
            .expect("reads")
            .tasks
            .len(),
        1
    );
}

#[tokio::test]
async fn subusers_need_schedule_update_for_task_changes() {
    let fixture = fixture().await;
    let owner = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&owner, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("a valid schedule");
    let schedule = created.schedule.id();
    let task = fixture
        .service
        .create_task(
            &owner,
            fixture.server,
            schedule,
            new_task("power", "start", None, 0),
        )
        .await
        .expect("a task");
    let reader = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleRead]);
    assert!(matches!(
        fixture
            .service
            .create_task(
                &reader,
                fixture.server,
                schedule,
                new_task("power", "start", None, 0)
            )
            .await,
        Err(DomainError::Forbidden)
    ));
    assert!(matches!(
        fixture
            .service
            .update_task(
                &reader,
                fixture.server,
                schedule,
                task.id(),
                ScheduleTaskChanges::default()
            )
            .await,
        Err(DomainError::Forbidden)
    ));
    assert!(matches!(
        fixture
            .service
            .delete_task(&reader, fixture.server, schedule, task.id())
            .await,
        Err(DomainError::Forbidden)
    ));
    let stranger = stranger_actor(&fixture);
    assert!(matches!(
        fixture
            .service
            .create_task(
                &stranger,
                fixture.server,
                schedule,
                new_task("power", "start", None, 0)
            )
            .await,
        Err(DomainError::NotFound { .. })
    ));
}
