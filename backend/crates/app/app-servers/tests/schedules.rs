//! Schedule use cases: validation, next-run computation, permissions, and
//! activity records.

use std::sync::Arc;

use app_servers::{
    Actor, SCHEDULE_DOCUMENT_VERSION, ScheduleDocument, ScheduleService, ScheduleTaskDocument,
    TaskTypeRegistry,
};
use domain_access::{PermissionSet, ServerAccess, ServerPermission, ServerPermissionSet};
use domain_extensions::{ExtensionPointRegistry, ResolvedExtensionPoints, TaskTypeDefinition};
use domain_servers::fakes::{FakeJobQueue, InMemoryScheduleRepository, InMemoryServerRepository};
use domain_servers::job::Job;
use domain_servers::{
    FeatureLimits, NewSchedule, NewScheduleTask, Schedule, ScheduleChanges, ScheduleTask, Server,
    ServerKind, ServerOwner, ServerRepository, ServerSpec,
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
    jobs: Arc<FakeJobQueue>,
    activity: domain_audit::AuditContract,
    owner: UserId,
    server: ServerId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    fixture_with_limit(10).await
}

async fn fixture_with_limit(limit: u32) -> Fixture {
    fixture_with(limit, TaskTypeRegistry::builtin()).await
}

async fn fixture_with(limit: u32, task_types: TaskTypeRegistry) -> Fixture {
    let node = NodeId::new();
    let owner = UserId::new();
    let servers = Arc::new(InMemoryServerRepository::default());
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_feature_limits(FeatureLimits::new(0, 0, 1));
    servers.create(&server).await.expect("the server is stored");
    let jobs = Arc::new(FakeJobQueue::default());
    let clock = Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));
    let activity = domain_audit::fakes::in_memory_contract();
    let service = ScheduleService::new(
        Arc::new(InMemoryScheduleRepository::default()),
        servers.clone(),
        jobs.clone(),
        activity.sink.clone(),
        clock,
    )
    .with_task_limit(limit)
    .with_task_types(task_types);

    Fixture {
        service,
        servers,
        jobs,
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
        access_token: None,
        audit: domain_audit::AuditContext::user(fixture.owner),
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
        access_token: None,
        audit: domain_audit::AuditContext::user(user),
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
        access_token: None,
        audit: domain_audit::AuditContext::user(user),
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

#[expect(
    clippy::too_many_lines,
    reason = "the scenario walks create, list, update, task storage, delete, and activity"
)]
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

    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    for event in [
        "server:schedule.create",
        "server:schedule.update",
        "server:schedule.delete",
    ] {
        let record = records
            .iter()
            .find(|record| record.event().as_str() == event)
            .unwrap_or_else(|| panic!("a {event} record"));
        assert_eq!(
            record.actor().and_then(domain_audit::Actor::user_id),
            Some(fixture.owner)
        );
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
fn document(name: &str) -> ScheduleDocument {
    ScheduleDocument {
        version: SCHEDULE_DOCUMENT_VERSION,
        name: name.to_owned(),
        minute: "0".to_owned(),
        hour: "4".to_owned(),
        day_of_month: "*".to_owned(),
        month: "*".to_owned(),
        day_of_week: "*".to_owned(),
        timezone: "America/New_York".to_owned(),
        active: true,
        online_only: true,
        tasks: vec![
            ScheduleTaskDocument {
                action: "power".to_owned(),
                payload: "restart".to_owned(),
                offset: 60,
                queued: false,
                continue_on_failure: false,
            },
            ScheduleTaskDocument {
                action: "command".to_owned(),
                payload: "say hello".to_owned(),
                offset: 120,
                queued: true,
                continue_on_failure: true,
            },
            ScheduleTaskDocument {
                action: "delete_files".to_owned(),
                payload: "/tmp/logs".to_owned(),
                offset: 0,
                queued: false,
                continue_on_failure: false,
            },
            ScheduleTaskDocument {
                action: "backup".to_owned(),
                payload: String::new(),
                offset: 900,
                queued: false,
                continue_on_failure: true,
            },
        ],
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the round-trip scenario covers export, import, re-export, and activity"
)]
#[tokio::test]
async fn export_then_import_preserves_cron_fields_and_tasks() {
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
        .expect("the owner creates a schedule");
    for task in [
        ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id: created.schedule.id(),
                action: "power".to_owned(),
                payload: "restart".to_owned(),
                sequence: 1,
                offset_seconds: 60,
                queued: false,
                continue_on_failure: false,
            },
        )
        .expect("a valid task"),
        ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id: created.schedule.id(),
                action: "command".to_owned(),
                payload: "say hello".to_owned(),
                sequence: 2,
                offset_seconds: 120,
                queued: true,
                continue_on_failure: true,
            },
        )
        .expect("a valid task"),
    ] {
        fixture
            .service
            .schedules()
            .create_task(&task)
            .await
            .expect("the task is stored");
    }

    let exported = fixture
        .service
        .export(&actor, fixture.server, created.schedule.id())
        .await
        .expect("the owner exports the schedule");
    assert_eq!(exported.version, SCHEDULE_DOCUMENT_VERSION);
    assert_eq!(exported.name, "daily");
    assert_eq!(exported.minute, "0");
    assert_eq!(exported.hour, "4");
    assert_eq!(exported.day_of_month, "*");
    assert_eq!(exported.month, "*");
    assert_eq!(exported.day_of_week, "*");
    assert_eq!(exported.timezone, "America/New_York");
    assert!(exported.active);
    assert!(!exported.online_only);
    assert_eq!(exported.tasks.len(), 2);
    assert_eq!(exported.tasks[0].action, "power");
    assert_eq!(exported.tasks[0].payload, "restart");
    assert_eq!(exported.tasks[0].offset, 60);
    assert_eq!(exported.tasks[1].action, "command");
    assert_eq!(exported.tasks[1].payload, "say hello");
    assert_eq!(exported.tasks[1].offset, 120);
    assert!(exported.tasks[1].queued);
    assert!(exported.tasks[1].continue_on_failure);

    let imported = fixture
        .service
        .import(&actor, fixture.server, exported.clone())
        .await
        .expect("the owner imports the schedule");
    assert_ne!(imported.schedule.id(), created.schedule.id());
    assert_eq!(imported.schedule.name(), "daily");
    assert_eq!(imported.schedule.minute(), "0");
    assert_eq!(imported.schedule.hour(), "4");
    assert_eq!(imported.schedule.day_of_month(), "*");
    assert_eq!(imported.schedule.month(), "*");
    assert_eq!(imported.schedule.day_of_week(), "*");
    assert_eq!(imported.schedule.timezone(), "America/New_York");
    assert!(imported.schedule.is_active());
    assert!(!imported.schedule.is_online_only());
    assert_eq!(
        imported.schedule.next_run_at(),
        created.schedule.next_run_at()
    );
    assert_eq!(imported.tasks.len(), 2);
    assert_eq!(imported.tasks[0].action(), "power");
    assert_eq!(imported.tasks[0].payload(), "restart");
    assert_eq!(imported.tasks[0].sequence(), 1);
    assert_eq!(imported.tasks[0].offset_seconds(), 60);
    assert_eq!(imported.tasks[1].action(), "command");
    assert_eq!(imported.tasks[1].payload(), "say hello");
    assert_eq!(imported.tasks[1].sequence(), 2);
    assert_eq!(imported.tasks[1].offset_seconds(), 120);
    assert!(imported.tasks[1].is_queued());
    assert!(imported.tasks[1].continue_on_failure());

    let reexported = fixture
        .service
        .export(&actor, fixture.server, imported.schedule.id())
        .await
        .expect("the owner exports the imported schedule");
    assert_eq!(reexported, exported);

    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    assert!(
        records.iter().any(|record| {
            record.event().as_str() == "server:schedule.create"
                && record.properties()["schedule"] == imported.schedule.id().to_string()
        }),
        "importing records a schedule create event for the new schedule"
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "the invalid-document scenario covers every rejected task field and schedule field"
)]
#[tokio::test]
async fn import_rejects_invalid_documents_without_saving() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);

    let mut unknown_action = document("daily");
    unknown_action.tasks[0].action = "explode".to_owned();
    let error = fixture
        .service
        .import(&actor, fixture.server, unknown_action)
        .await
        .expect_err("an unknown action is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("unknown task action `explode`")
        ),
        "unexpected error: {error:?}"
    );

    let mut invalid_power = document("daily");
    invalid_power.tasks[0].payload = "explode".to_owned();
    let error = fixture
        .service
        .import(&actor, fixture.server, invalid_power)
        .await
        .expect_err("an invalid power payload is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("unknown power action `explode`")
        ),
        "unexpected error: {error:?}"
    );

    let mut blank_command = document("daily");
    blank_command.tasks[1].payload = "  ".to_owned();
    let error = fixture
        .service
        .import(&actor, fixture.server, blank_command)
        .await
        .expect_err("a blank command payload is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("task 2: payload: blank")
        ),
        "unexpected error: {error:?}"
    );

    let mut offset = document("daily");
    offset.tasks[0].offset = 901;
    let error = fixture
        .service
        .import(&actor, fixture.server, offset)
        .await
        .expect_err("an offset above the limit is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("offset")
        ),
        "unexpected error: {error:?}"
    );

    let mut version = document("daily");
    version.version = 99;
    let error = fixture
        .service
        .import(&actor, fixture.server, version)
        .await
        .expect_err("an unsupported version is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation {
                field: "version",
                ..
            }
        ),
        "unexpected error: {error:?}"
    );

    let mut cron = document("daily");
    cron.minute = "61".to_owned();
    let error = fixture
        .service
        .import(&actor, fixture.server, cron)
        .await
        .expect_err("an invalid cron field is rejected");
    assert!(
        matches!(
            &error,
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
        "no invalid document creates a schedule"
    );
    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    assert!(records.is_empty(), "no invalid document records activity");
}

#[tokio::test]
async fn import_accepts_extension_registered_task_actions() {
    let extensions = Arc::new(ExtensionPointRegistry::new());
    extensions
        .register(
            "audit",
            ResolvedExtensionPoints {
                task_types: vec![TaskTypeDefinition {
                    action: "audit_flush".to_owned(),
                    permission: ServerPermission::StartupUpdate,
                }],
                ..ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");
    let task_types = TaskTypeRegistry::builtin().with_extension_points(extensions);
    let fixture = fixture_with(10, task_types).await;
    let actor = owner_actor(&fixture);
    let mut extension_document = document("extension");
    extension_document.tasks = vec![ScheduleTaskDocument {
        action: "audit_flush".to_owned(),
        payload: String::new(),
        offset: 0,
        queued: false,
        continue_on_failure: false,
    }];

    let imported = fixture
        .service
        .import(&actor, fixture.server, extension_document)
        .await
        .expect("a registered extension action imports");
    assert_eq!(imported.tasks.len(), 1);
    assert_eq!(imported.tasks[0].action(), "audit_flush");
}

#[tokio::test]
async fn import_rejects_documents_over_the_task_limit() {
    let fixture = fixture_with_limit(2).await;
    let actor = owner_actor(&fixture);
    let mut over_limit = document("too-many");
    over_limit.tasks.truncate(3);

    let error = fixture
        .service
        .import(&actor, fixture.server, over_limit)
        .await
        .expect_err("a document over the task limit is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("at most 2 tasks")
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
        "no over-limit document creates a schedule"
    );

    let mut at_limit = document("at-limit");
    at_limit.tasks.truncate(2);
    let imported = fixture
        .service
        .import(&actor, fixture.server, at_limit)
        .await
        .expect("a document at the task limit imports");
    assert_eq!(imported.tasks.len(), 2);
}

#[tokio::test]
async fn import_enforces_task_action_permissions() {
    let fixture = fixture().await;
    let creator = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleCreate]);
    let mut command = document("denied");
    command.tasks = vec![ScheduleTaskDocument {
        action: "command".to_owned(),
        payload: "say hello".to_owned(),
        offset: 0,
        queued: false,
        continue_on_failure: false,
    }];

    let error = fixture
        .service
        .import(&creator, fixture.server, command)
        .await
        .expect_err("a task action without its permission is rejected");
    assert!(
        matches!(error, DomainError::Forbidden),
        "unexpected error: {error:?}"
    );
    assert!(
        fixture
            .service
            .list(&owner_actor(&fixture), fixture.server)
            .await
            .expect("listing succeeds")
            .is_empty(),
        "no denied document creates a schedule"
    );
}

#[tokio::test]
async fn import_rejects_backup_tasks_at_zero_backup_limit() {
    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let mut server = fixture
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("the server exists");
    server.set_feature_limits(FeatureLimits::new(0, 0, 0));
    fixture.servers.update(&server).await.expect("updates");
    let mut backup = document("backup");
    backup.tasks = vec![ScheduleTaskDocument {
        action: "backup".to_owned(),
        payload: String::new(),
        offset: 0,
        queued: false,
        continue_on_failure: false,
    }];

    let error = fixture
        .service
        .import(&actor, fixture.server, backup)
        .await
        .expect_err("a backup task at zero backup limit is rejected");
    assert!(
        matches!(
            &error,
            DomainError::Validation { field: "tasks", reason }
                if reason.contains("backup limit is zero")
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
        "no zero-backup-limit document creates a schedule"
    );
}

#[tokio::test]
async fn export_requires_read_and_import_requires_create() {
    let fixture = fixture().await;
    let owner = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&owner, fixture.server, daily("daily", "4", "UTC"))
        .await
        .expect("the owner creates a schedule");
    let exported = fixture
        .service
        .export(&owner, fixture.server, created.schedule.id())
        .await
        .expect("the owner exports the schedule");

    let reader = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleRead]);
    fixture
        .service
        .export(&reader, fixture.server, created.schedule.id())
        .await
        .expect("a schedule reader exports");
    assert!(
        matches!(
            fixture
                .service
                .import(&reader, fixture.server, document("copy"))
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule reader cannot import"
    );

    let creator = subuser_actor(
        &fixture,
        UserId::new(),
        &[
            ServerPermission::ScheduleCreate,
            ServerPermission::ControlRestart,
            ServerPermission::ControlConsole,
        ],
    );
    assert!(
        matches!(
            fixture
                .service
                .export(&creator, fixture.server, created.schedule.id())
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule creator cannot export"
    );
    fixture
        .service
        .import(&creator, fixture.server, exported)
        .await
        .expect("a schedule creator imports");

    let stranger = stranger_actor(&fixture);
    assert!(
        matches!(
            fixture
                .service
                .export(&stranger, fixture.server, created.schedule.id())
                .await,
            Err(DomainError::NotFound { .. })
        ),
        "a stranger cannot export"
    );
    assert!(
        matches!(
            fixture
                .service
                .import(&stranger, fixture.server, document("copy"))
                .await,
            Err(DomainError::NotFound { .. })
        ),
        "a stranger cannot import"
    );
}

#[tokio::test]
async fn import_from_url_reads_the_document() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let fixture = fixture().await;
    let actor = owner_actor(&fixture);
    let body = serde_json::to_vec(&document("from-url")).expect("the document serializes");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("a connection");
        let mut request = [0_u8; 2048];
        let _ = stream.read(&mut request).await;
        let header = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        stream
            .write_all(header.as_bytes())
            .await
            .expect("the header writes");
        stream.write_all(&body).await.expect("the body writes");
    });

    let imported = fixture
        .service
        .import_from_url(
            &actor,
            fixture.server,
            &format!("http://{address}/schedule.json"),
        )
        .await
        .expect("the document is imported from the URL");
    server.await.expect("the server task finishes");
    assert_eq!(imported.schedule.name(), "from-url");
    assert_eq!(imported.tasks.len(), 4);

    let error = fixture
        .service
        .import_from_url(&actor, fixture.server, "ftp://example.test/schedule.json")
        .await
        .expect_err("a non-http URL is rejected");
    assert!(
        matches!(error, DomainError::Validation { field: "url", .. }),
        "unexpected error: {error:?}"
    );
}

#[tokio::test]
async fn manual_run_enqueues_the_job_for_an_inactive_schedule() {
    let fixture = fixture().await;
    let owner = owner_actor(&fixture);
    let created = fixture
        .service
        .create(&owner, fixture.server, daily("nightly", "4", "UTC"))
        .await
        .expect("the owner creates a schedule");
    let schedule_id = created.schedule.id();
    fixture
        .service
        .update(
            &owner,
            fixture.server,
            schedule_id,
            ScheduleChanges {
                active: Some(false),
                ..ScheduleChanges::default()
            },
        )
        .await
        .expect("the schedule is disabled");

    fixture
        .service
        .run_now(&owner, fixture.server, schedule_id)
        .await
        .expect("the owner runs the schedule manually");

    assert_eq!(
        fixture.jobs.enqueued(),
        vec![Job::RunSchedule { schedule_id }],
        "the manual run enqueues the worker job"
    );
    let page = domain_audit::AuditRepository::query_activity(
        fixture.activity.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    assert!(
        records
            .iter()
            .any(|record| record.event().as_str() == "server:schedule.execute"),
        "a schedule execute activity record exists"
    );

    let reader = subuser_actor(&fixture, UserId::new(), &[ServerPermission::ScheduleRead]);
    assert!(
        matches!(
            fixture
                .service
                .run_now(&reader, fixture.server, schedule_id)
                .await,
            Err(DomainError::Forbidden)
        ),
        "a schedule reader cannot run the schedule"
    );
    let stranger = stranger_actor(&fixture);
    assert!(
        matches!(
            fixture
                .service
                .run_now(&stranger, fixture.server, schedule_id)
                .await,
            Err(DomainError::NotFound { .. })
        ),
        "a stranger cannot run the schedule"
    );
}
