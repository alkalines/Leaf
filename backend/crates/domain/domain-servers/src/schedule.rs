//! Per-server cron schedules and their ordered tasks.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ScheduleTaskId, ServerId};
use serde::{Deserialize, Serialize};

use crate::cron::CronExpression;

/// The longest a task may wait after the schedule starts, in seconds.
pub const MAX_TASK_OFFSET_SECONDS: u32 = 900;

/// The fields a caller supplies to create a schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSchedule {
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name.
    pub timezone: String,
    /// Whether the schedule runs at its next run time.
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    pub online_only: bool,
}

/// The fields a caller may change on a schedule; `None` keeps the current
/// value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleChanges {
    /// The replacement name.
    pub name: Option<String>,
    /// The replacement cron minute field.
    pub minute: Option<String>,
    /// The replacement cron hour field.
    pub hour: Option<String>,
    /// The replacement cron day-of-month field.
    pub day_of_month: Option<String>,
    /// The replacement cron month field.
    pub month: Option<String>,
    /// The replacement cron day-of-week field.
    pub day_of_week: Option<String>,
    /// The replacement IANA time zone name.
    pub timezone: Option<String>,
    /// The replacement active flag.
    pub active: Option<bool>,
    /// The replacement online-only flag.
    pub online_only: Option<bool>,
}

/// A schedule as stored, including the next run the panel last computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSchedule {
    /// The schedule id.
    pub id: ScheduleId,
    /// The server the schedule belongs to.
    pub server_id: ServerId,
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name.
    pub timezone: String,
    /// Whether the schedule runs at its next run time.
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    pub online_only: bool,
    /// Whether a run is in progress.
    pub processing: bool,
    /// The next computed run.
    pub next_run_at: jiff::Timestamp,
    /// When the schedule was created.
    pub created_at: jiff::Timestamp,
    /// When the schedule last changed.
    pub updated_at: jiff::Timestamp,
}

/// One per-server cron schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    id: ScheduleId,
    server_id: ServerId,
    name: String,
    minute: String,
    hour: String,
    day_of_month: String,
    month: String,
    day_of_week: String,
    timezone: String,
    active: bool,
    online_only: bool,
    processing: bool,
    next_run_at: jiff::Timestamp,
    created_at: jiff::Timestamp,
    updated_at: jiff::Timestamp,
}

impl Schedule {
    /// Build a validated schedule and compute its next run in its time zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, an invalid cron
    /// field, or an unknown time zone.
    pub fn new(
        id: ScheduleId,
        server_id: ServerId,
        new: NewSchedule,
        now: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        let NewSchedule {
            name,
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            timezone,
            active,
            online_only,
        } = new;
        let name = validate_name(&name)?;
        let minute = minute.trim().to_owned();
        let hour = hour.trim().to_owned();
        let day_of_month = day_of_month.trim().to_owned();
        let month = month.trim().to_owned();
        let day_of_week = day_of_week.trim().to_owned();
        let (timezone, zone) = parse_timezone(&timezone)?;
        let expression =
            CronExpression::parse(&minute, &hour, &day_of_month, &month, &day_of_week)?;
        let next_run_at = expression.next_run(now, &zone)?;

        Ok(Self {
            id,
            server_id,
            name,
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            timezone,
            active,
            online_only,
            processing: false,
            next_run_at,
            created_at: now,
            updated_at: now,
        })
    }

    /// Rebuild a schedule from stored fields without recomputing its next run.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a stored name, cron field, or
    /// time zone no longer validates.
    pub fn restore(stored: StoredSchedule) -> Result<Self, DomainError> {
        let StoredSchedule {
            id,
            server_id,
            name,
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            timezone,
            active,
            online_only,
            processing,
            next_run_at,
            created_at,
            updated_at,
        } = stored;
        let name = validate_name(&name)?;
        let minute = minute.trim().to_owned();
        let hour = hour.trim().to_owned();
        let day_of_month = day_of_month.trim().to_owned();
        let month = month.trim().to_owned();
        let day_of_week = day_of_week.trim().to_owned();
        let (timezone, _) = parse_timezone(&timezone)?;
        CronExpression::parse(&minute, &hour, &day_of_month, &month, &day_of_week)?;

        Ok(Self {
            id,
            server_id,
            name,
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            timezone,
            active,
            online_only,
            processing,
            next_run_at,
            created_at,
            updated_at,
        })
    }

    /// Apply changes and recompute the next run.
    ///
    /// Validation happens before any field changes, so a rejected update
    /// leaves the schedule untouched.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, an invalid cron
    /// field, or an unknown time zone.
    pub fn update(
        &mut self,
        changes: ScheduleChanges,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let ScheduleChanges {
            name,
            minute,
            hour,
            day_of_month,
            month,
            day_of_week,
            timezone,
            active,
            online_only,
        } = changes;
        let name = match name {
            Some(name) => validate_name(&name)?,
            None => self.name.clone(),
        };
        let minute = match minute {
            Some(text) => text.trim().to_owned(),
            None => self.minute.clone(),
        };
        let hour = match hour {
            Some(text) => text.trim().to_owned(),
            None => self.hour.clone(),
        };
        let day_of_month = match day_of_month {
            Some(text) => text.trim().to_owned(),
            None => self.day_of_month.clone(),
        };
        let month = match month {
            Some(text) => text.trim().to_owned(),
            None => self.month.clone(),
        };
        let day_of_week = match day_of_week {
            Some(text) => text.trim().to_owned(),
            None => self.day_of_week.clone(),
        };
        let timezone = match timezone {
            Some(text) => text.trim().to_owned(),
            None => self.timezone.clone(),
        };
        let active = active.unwrap_or(self.active);
        let online_only = online_only.unwrap_or(self.online_only);
        let (timezone, zone) = parse_timezone(&timezone)?;
        let expression =
            CronExpression::parse(&minute, &hour, &day_of_month, &month, &day_of_week)?;
        let next_run_at = expression.next_run(now, &zone)?;

        self.name = name;
        self.minute = minute;
        self.hour = hour;
        self.day_of_month = day_of_month;
        self.month = month;
        self.day_of_week = day_of_week;
        self.timezone = timezone;
        self.active = active;
        self.online_only = online_only;
        self.next_run_at = next_run_at;
        self.updated_at = now;

        Ok(())
    }

    /// The schedule id.
    #[must_use]
    pub fn id(&self) -> ScheduleId {
        self.id
    }
    /// The server the schedule belongs to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }
    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The cron minute field.
    #[must_use]
    pub fn minute(&self) -> &str {
        &self.minute
    }
    /// The cron hour field.
    #[must_use]
    pub fn hour(&self) -> &str {
        &self.hour
    }
    /// The cron day-of-month field.
    #[must_use]
    pub fn day_of_month(&self) -> &str {
        &self.day_of_month
    }
    /// The cron month field.
    #[must_use]
    pub fn month(&self) -> &str {
        &self.month
    }
    /// The cron day-of-week field.
    #[must_use]
    pub fn day_of_week(&self) -> &str {
        &self.day_of_week
    }
    /// The IANA time zone name.
    #[must_use]
    pub fn timezone(&self) -> &str {
        &self.timezone
    }
    /// Whether the schedule runs at its next run time.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// Whether the schedule skips when the server is not online.
    #[must_use]
    pub fn is_online_only(&self) -> bool {
        self.online_only
    }

    /// Whether a run is in progress.
    #[must_use]
    pub fn is_processing(&self) -> bool {
        self.processing
    }

    /// Claim the schedule for one run.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a run is already in progress.
    pub fn begin_processing(&mut self) -> Result<(), DomainError> {
        if self.processing {
            return Err(DomainError::conflict("the schedule is already processing"));
        }
        self.processing = true;
        Ok(())
    }

    /// Release the schedule after a run, whether it succeeded or not.
    pub fn finish_processing(&mut self) {
        self.processing = false;
    }
    /// The next computed run.
    #[must_use]
    pub fn next_run_at(&self) -> jiff::Timestamp {
        self.next_run_at
    }
    /// When the schedule was created.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }
    /// When the schedule last changed.
    #[must_use]
    pub fn updated_at(&self) -> jiff::Timestamp {
        self.updated_at
    }

    /// Recompute the next run strictly after `now` in the schedule's time zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the stored cron fields or time
    /// zone no longer parse, or no run falls within the next eight years.
    pub fn advance_next_run(&mut self, now: jiff::Timestamp) -> Result<(), DomainError> {
        let (_, zone) = parse_timezone(&self.timezone)?;
        let expression = CronExpression::parse(
            &self.minute,
            &self.hour,
            &self.day_of_month,
            &self.month,
            &self.day_of_week,
        )?;
        self.next_run_at = expression.next_run(now, &zone)?;
        Ok(())
    }
}

/// The fields a caller supplies to build a schedule task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScheduleTask {
    /// The schedule the task belongs to.
    pub schedule_id: ScheduleId,
    /// The task action, such as `power`, `command`, `delete_files`, or
    /// `backup`.
    pub action: String,
    /// The action payload.
    pub payload: String,
    /// The 1-based position in the schedule.
    pub sequence: u32,
    /// Seconds to wait after the schedule starts, from 0 to 900.
    pub offset_seconds: u32,
    /// Whether the task waits for the server's queue instead of running at
    /// once.
    pub queued: bool,
    /// Whether a failure lets the next task run.
    pub continue_on_failure: bool,
}

/// The fields a caller may change on a schedule task; `None` keeps the
/// current value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleTaskChanges {
    /// The replacement action.
    pub action: Option<String>,
    /// The replacement payload.
    pub payload: Option<String>,
    /// The replacement 1-based sequence position.
    pub sequence: Option<u32>,
    /// The replacement offset from 0 to 900 seconds.
    pub offset_seconds: Option<u32>,
    /// The replacement queued flag.
    pub queued: Option<bool>,
    /// The replacement continue-on-failure flag.
    pub continue_on_failure: Option<bool>,
}

/// One task in a schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleTask {
    id: ScheduleTaskId,
    schedule_id: ScheduleId,
    action: String,
    payload: String,
    sequence: u32,
    offset_seconds: u32,
    queued: bool,
    continue_on_failure: bool,
}

impl ScheduleTask {
    /// Build a validated schedule task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank action, a sequence
    /// below 1, or an offset above 900 seconds.
    pub fn new(id: ScheduleTaskId, new: NewScheduleTask) -> Result<Self, DomainError> {
        let action = new.action.trim();
        if action.is_empty() {
            return Err(DomainError::validation("action", "blank"));
        }
        if new.sequence == 0 {
            return Err(DomainError::validation("sequence", "must be at least 1"));
        }
        if new.offset_seconds > MAX_TASK_OFFSET_SECONDS {
            return Err(DomainError::validation(
                "offset",
                format!("must be between 0 and {MAX_TASK_OFFSET_SECONDS}"),
            ));
        }

        Ok(Self {
            id,
            schedule_id: new.schedule_id,
            action: action.to_owned(),
            payload: new.payload,
            sequence: new.sequence,
            offset_seconds: new.offset_seconds,
            queued: new.queued,
            continue_on_failure: new.continue_on_failure,
        })
    }

    /// Apply changes to the task.
    ///
    /// Validation happens before any field changes, so a rejected update
    /// leaves the task untouched.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank action, a sequence
    /// below 1, or an offset above 900 seconds.
    pub fn update(&mut self, changes: ScheduleTaskChanges) -> Result<(), DomainError> {
        let action = match changes.action {
            Some(action) => {
                let trimmed = action.trim();
                if trimmed.is_empty() {
                    return Err(DomainError::validation("action", "blank"));
                }
                trimmed.to_owned()
            }
            None => self.action.clone(),
        };
        let sequence = changes.sequence.unwrap_or(self.sequence);
        if sequence == 0 {
            return Err(DomainError::validation("sequence", "must be at least 1"));
        }
        let offset_seconds = changes.offset_seconds.unwrap_or(self.offset_seconds);
        if offset_seconds > MAX_TASK_OFFSET_SECONDS {
            return Err(DomainError::validation(
                "offset",
                format!("must be between 0 and {MAX_TASK_OFFSET_SECONDS}"),
            ));
        }

        self.action = action;
        if let Some(payload) = changes.payload {
            self.payload = payload;
        }
        self.sequence = sequence;
        self.offset_seconds = offset_seconds;
        if let Some(queued) = changes.queued {
            self.queued = queued;
        }
        if let Some(continue_on_failure) = changes.continue_on_failure {
            self.continue_on_failure = continue_on_failure;
        }

        Ok(())
    }

    /// The task id.
    #[must_use]
    pub fn id(&self) -> ScheduleTaskId {
        self.id
    }
    /// The schedule the task belongs to.
    #[must_use]
    pub fn schedule_id(&self) -> ScheduleId {
        self.schedule_id
    }
    /// The task action.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }
    /// The action payload.
    #[must_use]
    pub fn payload(&self) -> &str {
        &self.payload
    }
    /// The 1-based position in the schedule.
    #[must_use]
    pub fn sequence(&self) -> u32 {
        self.sequence
    }
    /// Seconds to wait after the schedule starts.
    #[must_use]
    pub fn offset_seconds(&self) -> u32 {
        self.offset_seconds
    }
    /// Whether the task waits for the server's queue.
    #[must_use]
    pub fn is_queued(&self) -> bool {
        self.queued
    }
    /// Whether a failure lets the next task run.
    #[must_use]
    pub fn continue_on_failure(&self) -> bool {
        self.continue_on_failure
    }
}

/// Storage for schedules and their tasks.
///
/// Deleting a schedule removes its tasks with it.
#[async_trait]
pub trait ScheduleRepository: Send + Sync {
    /// Store a new schedule.
    async fn create(&self, schedule: &Schedule) -> Result<(), DomainError>;
    /// Replace an existing schedule.
    async fn update(&self, schedule: &Schedule) -> Result<(), DomainError>;
    /// Find a schedule by id.
    async fn find_by_id(&self, id: ScheduleId) -> Result<Option<Schedule>, DomainError>;
    /// List a server's schedules.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Schedule>, DomainError>;
    /// List schedules whose next run time is at or before `now`, oldest first.
    async fn list_due(&self, now: jiff::Timestamp) -> Result<Vec<Schedule>, DomainError>;
    /// Atomically mark the schedule processing when it is not already.
    ///
    /// Returns `false` when the schedule is already processing or absent, so
    /// two workers can never start the same run.
    async fn claim_processing(&self, id: ScheduleId) -> Result<bool, DomainError>;
    /// Delete a schedule and its tasks.
    async fn delete(&self, id: ScheduleId) -> Result<(), DomainError>;
    /// Store a task on a schedule.
    async fn create_task(&self, task: &ScheduleTask) -> Result<(), DomainError>;
    /// List a schedule's tasks in sequence order.
    async fn list_tasks(&self, schedule_id: ScheduleId) -> Result<Vec<ScheduleTask>, DomainError>;
    /// Replace an existing task.
    async fn update_task(&self, task: &ScheduleTask) -> Result<(), DomainError>;
    /// Delete a task.
    async fn delete_task(&self, id: ScheduleTaskId) -> Result<(), DomainError>;
}

fn validate_name(name: &str) -> Result<String, DomainError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation("name", "blank"));
    }
    if trimmed.chars().count() > 255 {
        return Err(DomainError::validation("name", "at most 255 characters"));
    }
    Ok(trimmed.to_owned())
}

fn parse_timezone(name: &str) -> Result<(String, jiff::tz::TimeZone), DomainError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation("timezone", "blank"));
    }
    let zone = jiff::tz::TimeZone::get(trimmed).map_err(|_| {
        DomainError::validation("timezone", format!("unknown timezone `{trimmed}`"))
    })?;
    Ok((trimmed.to_owned(), zone))
}

/// The rows a schedule points at, which an adapter backed by foreign keys needs
/// to exist before the schedule row can be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed {
    /// The server the schedules belong to.
    pub server: ServerId,
    /// Another server, for list filtering cases.
    pub other_server: ServerId,
}

/// Run the [`ScheduleRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn ScheduleRepository>, Seed)>,
{
    creates_and_finds_by_id(build().await).await;
    updates_an_existing_schedule(build().await).await;
    lists_by_server(build().await).await;
    claims_processing_once(build().await).await;
    lists_due_schedules(build().await).await;
    stores_and_lists_tasks_in_sequence(build().await).await;
    updates_and_deletes_tasks(build().await).await;
    deletes_a_schedule_and_its_tasks(build().await).await;
    reports_a_missing_schedule_as_absent(build().await).await;
}

fn now() -> jiff::Timestamp {
    "2026-12-15T10:00:00Z"
        .parse()
        .expect("the contract instant is valid")
}

fn schedule(seed: Seed, name: &str) -> Schedule {
    Schedule::new(
        ScheduleId::new(),
        seed.server,
        NewSchedule {
            name: name.to_owned(),
            minute: "0".to_owned(),
            hour: "4".to_owned(),
            day_of_month: "*".to_owned(),
            month: "*".to_owned(),
            day_of_week: "*".to_owned(),
            timezone: "UTC".to_owned(),
            active: true,
            online_only: false,
        },
        now(),
    )
    .expect("a valid schedule")
}

fn task(schedule: &Schedule, sequence: u32, action: &str) -> ScheduleTask {
    ScheduleTask::new(
        ScheduleTaskId::new(),
        NewScheduleTask {
            schedule_id: schedule.id(),
            action: action.to_owned(),
            payload: String::new(),
            sequence,
            offset_seconds: 0,
            queued: false,
            continue_on_failure: false,
        },
    )
    .expect("a valid task")
}

async fn creates_and_finds_by_id((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn updates_an_existing_schedule((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let mut stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");

    stored
        .update(
            ScheduleChanges {
                name: Some("nightly".to_owned()),
                hour: Some("6".to_owned()),
                active: Some(false),
                ..ScheduleChanges::default()
            },
            now(),
        )
        .expect("update succeeds");
    repository.update(&stored).await.expect("update stores");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the schedule exists");
    assert_eq!(found.name(), "nightly");
    assert_eq!(found.hour(), "6");
    assert!(!found.is_active());
    assert_eq!(found.next_run_at(), stored.next_run_at());
}

async fn lists_by_server((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let first = schedule(seed, "first");
    let second = schedule(seed, "second");
    let other = Schedule::new(
        ScheduleId::new(),
        seed.other_server,
        NewSchedule {
            name: "other".to_owned(),
            minute: "0".to_owned(),
            hour: "4".to_owned(),
            day_of_month: "*".to_owned(),
            month: "*".to_owned(),
            day_of_week: "*".to_owned(),
            timezone: "UTC".to_owned(),
            active: true,
            online_only: false,
        },
        now(),
    )
    .expect("a valid schedule");
    for stored in [&first, &second, &other] {
        repository.create(stored).await.expect("create succeeds");
    }

    let listed = repository
        .list_by_server(seed.server)
        .await
        .expect("listing succeeds");
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|item| item.id() == first.id()));
    assert!(listed.iter().any(|item| item.id() == second.id()));
}

async fn lists_due_schedules((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");

    let due_before = repository.list_due(now()).await.expect("listing succeeds");
    assert!(due_before.is_empty(), "the schedule is not due yet");

    let due_at: jiff::Timestamp = "2026-12-16T04:00:00Z".parse().expect("a valid instant");
    let due = repository.list_due(due_at).await.expect("listing succeeds");
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id(), stored.id());
}

async fn claims_processing_once((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");

    assert!(
        repository
            .claim_processing(stored.id())
            .await
            .expect("claim succeeds"),
        "the first claim wins"
    );
    assert!(
        !repository
            .claim_processing(stored.id())
            .await
            .expect("claim succeeds"),
        "a second claim is refused"
    );
    let mut finished = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the schedule exists");
    assert!(finished.is_processing());
    finished.finish_processing();
    repository.update(&finished).await.expect("update succeeds");
    assert!(
        repository
            .claim_processing(stored.id())
            .await
            .expect("claim succeeds"),
        "a finished schedule can be claimed again"
    );
}

async fn stores_and_lists_tasks_in_sequence(
    (repository, seed): (Arc<dyn ScheduleRepository>, Seed),
) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");
    let later = task(&stored, 2, "command");
    let first = task(&stored, 1, "power");
    repository.create_task(&later).await.expect("task stores");
    repository.create_task(&first).await.expect("task stores");

    let listed = repository
        .list_tasks(stored.id())
        .await
        .expect("listing succeeds");
    let sequences: Vec<u32> = listed.iter().map(ScheduleTask::sequence).collect();
    assert_eq!(sequences, vec![1, 2]);
    assert_eq!(listed[0].action(), "power");
    assert_eq!(listed[1].action(), "command");
}

async fn updates_and_deletes_tasks((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");
    let first = task(&stored, 1, "power");
    let second = task(&stored, 2, "command");
    repository.create_task(&first).await.expect("task stores");
    repository.create_task(&second).await.expect("task stores");

    let mut moved = first.clone();
    moved
        .update(ScheduleTaskChanges {
            sequence: Some(2),
            ..ScheduleTaskChanges::default()
        })
        .expect("a valid task update");
    repository.update_task(&moved).await.expect("task updates");

    let mut last = second.clone();
    last.update(ScheduleTaskChanges {
        sequence: Some(1),
        ..ScheduleTaskChanges::default()
    })
    .expect("a valid task update");
    repository.update_task(&last).await.expect("task updates");

    let listed = repository
        .list_tasks(stored.id())
        .await
        .expect("listing succeeds");
    let sequences: Vec<u32> = listed.iter().map(ScheduleTask::sequence).collect();
    assert_eq!(sequences, vec![1, 2]);
    assert_eq!(listed[0].action(), "command");
    assert_eq!(listed[1].action(), "power");

    repository
        .delete_task(first.id())
        .await
        .expect("task deletes");
    let listed = repository
        .list_tasks(stored.id())
        .await
        .expect("listing succeeds");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), second.id());
}

async fn deletes_a_schedule_and_its_tasks((repository, seed): (Arc<dyn ScheduleRepository>, Seed)) {
    let stored = schedule(seed, "daily");
    repository.create(&stored).await.expect("create succeeds");
    repository
        .create_task(&task(&stored, 1, "power"))
        .await
        .expect("task stores");
    repository
        .create_task(&task(&stored, 2, "command"))
        .await
        .expect("task stores");

    repository
        .delete(stored.id())
        .await
        .expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        None
    );
    assert!(
        repository
            .list_tasks(stored.id())
            .await
            .expect("listing succeeds")
            .is_empty(),
        "the schedule's tasks are removed with it"
    );
}

async fn reports_a_missing_schedule_as_absent(
    (repository, _seed): (Arc<dyn ScheduleRepository>, Seed),
) {
    assert_eq!(
        repository
            .find_by_id(ScheduleId::new())
            .await
            .expect("lookup succeeds"),
        None
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_schedule(name: &str, hour: &str, timezone: &str) -> NewSchedule {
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

    fn instant(text: &str) -> jiff::Timestamp {
        text.parse().expect("a valid instant")
    }

    #[test]
    fn valid_schedule_computes_the_next_run_in_utc() {
        let schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");

        assert_eq!(schedule.name(), "daily");
        assert_eq!(schedule.next_run_at().to_string(), "2026-12-16T04:00:00Z");
        assert!(schedule.is_active());
        assert!(!schedule.is_online_only());
    }

    #[test]
    fn next_run_is_computed_in_the_schedule_time_zone() {
        let schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "America/New_York"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");

        assert_eq!(schedule.timezone(), "America/New_York");
        assert_eq!(schedule.next_run_at().to_string(), "2026-12-16T09:00:00Z");
    }

    #[test]
    fn invalid_cron_is_rejected_with_the_field_name() {
        let mut new = new_schedule("daily", "4", "UTC");
        new.minute = "61".to_owned();

        let error = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new,
            instant("2026-12-15T10:00:00Z"),
        )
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
    }

    #[test]
    fn blank_name_and_unknown_time_zone_are_rejected() {
        let error = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("  ", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect_err("a blank name is rejected");
        assert!(matches!(
            error,
            DomainError::Validation { field: "name", .. }
        ));

        let error = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "Mars/Olympus"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect_err("an unknown zone is rejected");
        assert!(matches!(
            error,
            DomainError::Validation {
                field: "timezone",
                ..
            }
        ));
    }

    #[test]
    fn update_recomputes_the_next_run() {
        let mut schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");

        schedule
            .update(
                ScheduleChanges {
                    hour: Some("6".to_owned()),
                    ..ScheduleChanges::default()
                },
                instant("2026-12-15T10:00:00Z"),
            )
            .expect("a valid update");

        assert_eq!(schedule.hour(), "6");
        assert_eq!(schedule.next_run_at().to_string(), "2026-12-16T06:00:00Z");
    }

    #[test]
    fn rejected_update_leaves_the_schedule_untouched() {
        let mut schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");
        let before = schedule.clone();

        let error = schedule
            .update(
                ScheduleChanges {
                    name: Some("changed".to_owned()),
                    minute: Some("99".to_owned()),
                    ..ScheduleChanges::default()
                },
                instant("2026-12-15T12:00:00Z"),
            )
            .expect_err("an invalid update is rejected");

        assert!(matches!(
            error,
            DomainError::Validation {
                field: "minute",
                ..
            }
        ));
        assert_eq!(schedule, before);
    }

    #[test]
    fn task_validates_action_sequence_and_offset() {
        let schedule_id = ScheduleId::new();
        let valid = ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id,
                action: "power".to_owned(),
                payload: "restart".to_owned(),
                sequence: 1,
                offset_seconds: 900,
                queued: true,
                continue_on_failure: true,
            },
        )
        .expect("a valid task");
        assert_eq!(valid.action(), "power");
        assert_eq!(valid.offset_seconds(), 900);
        assert!(valid.is_queued());
        assert!(valid.continue_on_failure());

        for (new, expected) in [
            (
                NewScheduleTask {
                    schedule_id,
                    action: "  ".to_owned(),
                    payload: String::new(),
                    sequence: 1,
                    offset_seconds: 0,
                    queued: false,
                    continue_on_failure: false,
                },
                "action",
            ),
            (
                NewScheduleTask {
                    schedule_id,
                    action: "power".to_owned(),
                    payload: String::new(),
                    sequence: 0,
                    offset_seconds: 0,
                    queued: false,
                    continue_on_failure: false,
                },
                "sequence",
            ),
            (
                NewScheduleTask {
                    schedule_id,
                    action: "power".to_owned(),
                    payload: String::new(),
                    sequence: 1,
                    offset_seconds: 901,
                    queued: false,
                    continue_on_failure: false,
                },
                "offset",
            ),
        ] {
            let error = ScheduleTask::new(ScheduleTaskId::new(), new).expect_err("invalid task");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == expected),
                "expected `{expected}` to be named, got {error:?}"
            );
        }
    }

    #[test]
    fn task_update_validates_before_changing_anything() {
        let schedule_id = ScheduleId::new();
        let mut task = ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id,
                action: "power".to_owned(),
                payload: "restart".to_owned(),
                sequence: 1,
                offset_seconds: 60,
                queued: false,
                continue_on_failure: false,
            },
        )
        .expect("a valid task");
        let before = task.clone();

        for (changes, expected) in [
            (
                ScheduleTaskChanges {
                    action: Some("  ".to_owned()),
                    ..ScheduleTaskChanges::default()
                },
                "action",
            ),
            (
                ScheduleTaskChanges {
                    sequence: Some(0),
                    ..ScheduleTaskChanges::default()
                },
                "sequence",
            ),
            (
                ScheduleTaskChanges {
                    offset_seconds: Some(901),
                    ..ScheduleTaskChanges::default()
                },
                "offset",
            ),
        ] {
            let error = task
                .update(changes)
                .expect_err("an invalid update is rejected");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == expected),
                "expected `{expected}` to be named, got {error:?}"
            );
            assert_eq!(task, before, "a rejected update leaves the task untouched");
        }

        task.update(ScheduleTaskChanges {
            action: Some("command".to_owned()),
            payload: Some("say hello".to_owned()),
            sequence: Some(2),
            offset_seconds: Some(900),
            queued: Some(true),
            continue_on_failure: Some(true),
        })
        .expect("a valid update");
        assert_eq!(task.action(), "command");
        assert_eq!(task.payload(), "say hello");
        assert_eq!(task.sequence(), 2);
        assert_eq!(task.offset_seconds(), 900);
        assert!(task.is_queued());
        assert!(task.continue_on_failure());
    }

    #[test]
    fn processing_guard_allows_only_one_run_at_a_time() {
        let mut schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");
        assert!(!schedule.is_processing());

        schedule
            .begin_processing()
            .expect("the first claim succeeds");
        assert!(schedule.is_processing());
        assert!(
            matches!(
                schedule.begin_processing(),
                Err(DomainError::Conflict { .. })
            ),
            "a second claim is refused"
        );

        schedule.finish_processing();
        assert!(!schedule.is_processing());
        schedule
            .begin_processing()
            .expect("a finished schedule can run again");
    }

    #[test]
    fn advancing_the_next_run_moves_to_the_following_slot() {
        let mut schedule = Schedule::new(
            ScheduleId::new(),
            ServerId::new(),
            new_schedule("daily", "4", "UTC"),
            instant("2026-12-15T10:00:00Z"),
        )
        .expect("a valid schedule");

        schedule
            .advance_next_run(instant("2026-12-16T04:00:00Z"))
            .expect("the next run advances");

        assert_eq!(schedule.next_run_at().to_string(), "2026-12-17T04:00:00Z");
    }
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_schedule_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn ScheduleRepository> =
                Arc::new(crate::fakes::InMemoryScheduleRepository::default());
            let seed = Seed {
                server: ServerId::new(),
                other_server: ServerId::new(),
            };
            (repository, seed)
        })
        .await;
    }
}
