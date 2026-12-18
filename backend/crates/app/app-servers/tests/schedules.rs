//! Schedule use cases: validation, next-run computation, permissions, and
//! activity records.

use std::sync::Arc;

use app_operations::ActivityService;
use app_servers::{Actor, ScheduleService};
use domain_access::{PermissionSet, ServerAccess, ServerPermission, ServerPermissionSet};
use domain_operations::ActivityFilter;
use domain_operations::fakes::InMemoryActivityRepository;
use domain_servers::fakes::{InMemoryScheduleRepository, InMemoryServerRepository};
use domain_servers::{
    NewSchedule, NewScheduleTask, Schedule, ScheduleChanges, ScheduleTask, Server, ServerKind,
    ServerOwner, ServerRepository, ServerSpec,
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
    );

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
