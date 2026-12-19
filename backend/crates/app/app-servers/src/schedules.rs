//! `ScheduleService`: per-server cron schedules and their task lists.

use std::sync::Arc;

use domain_access::ServerPermission;
use domain_audit::{AuditEvent, AuditSink, AuditSubject};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{
    NewSchedule, NewScheduleTask, Schedule, ScheduleChanges, ScheduleRepository, ScheduleTask,
    ScheduleTaskChanges, Server, ServerRepository,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ScheduleTaskId, ServerId};

use crate::Actor;
use crate::schedule_document::{
    MAX_SCHEDULE_DOCUMENT_BYTES, SCHEDULE_DOCUMENT_VERSION, ScheduleDocument, ScheduleTaskDocument,
    task_error,
};
use crate::task_types::TaskTypeRegistry;

/// The number of tasks a schedule holds when the panel does not configure a
/// different limit.
pub const DEFAULT_TASK_LIMIT: u32 = 10;

/// One schedule together with its ordered tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEntry {
    /// The schedule.
    pub schedule: Schedule,
    /// Its tasks in sequence order.
    pub tasks: Vec<ScheduleTask>,
}

/// The fields a caller supplies to add a task to a schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTask {
    /// The task action, such as `power`, `command`, `delete_files`, or
    /// `backup`.
    pub action: String,
    /// The action payload.
    pub payload: String,
    /// The 1-based position, or `None` to append after the last task.
    pub sequence: Option<u32>,
    /// Seconds to wait after the schedule starts, from 0 to 900.
    pub offset_seconds: u32,
    /// Whether the task waits for the server's queue.
    pub queued: bool,
    /// Whether a failure lets the next task run.
    pub continue_on_failure: bool,
}

/// Schedule CRUD use cases.
pub struct ScheduleService {
    schedules: Arc<dyn ScheduleRepository>,
    servers: Arc<dyn ServerRepository>,
    jobs: Arc<dyn JobQueue>,
    audit: Arc<dyn AuditSink>,
    clock: Arc<dyn Clock>,
    task_limit: u32,
    task_types: TaskTypeRegistry,
}

impl ScheduleService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        schedules: Arc<dyn ScheduleRepository>,
        servers: Arc<dyn ServerRepository>,
        jobs: Arc<dyn JobQueue>,
        audit: Arc<dyn AuditSink>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            schedules,
            servers,
            jobs,
            audit,
            clock,
            task_limit: DEFAULT_TASK_LIMIT,
            task_types: TaskTypeRegistry::builtin(),
        }
    }

    /// Replace the per-schedule task limit.
    #[must_use]
    pub fn with_task_limit(mut self, limit: u32) -> Self {
        self.task_limit = limit;
        self
    }

    /// Replace the registered task actions.
    #[must_use]
    pub fn with_task_types(mut self, task_types: TaskTypeRegistry) -> Self {
        self.task_types = task_types;
        self
    }

    /// The registered task actions schedules accept.
    #[must_use]
    pub fn task_types(&self) -> &TaskTypeRegistry {
        &self.task_types
    }

    /// The schedule repository behind this service.
    #[must_use]
    pub fn schedules(&self) -> &dyn ScheduleRepository {
        self.schedules.as_ref()
    }

    /// Every schedule of a server with its tasks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Forbidden`] without schedule read permission.
    pub async fn list(
        &self,
        actor: &Actor,
        server_id: ServerId,
    ) -> Result<Vec<ScheduleEntry>, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleRead)
            .await?;

        let mut entries = Vec::new();
        for schedule in self.schedules.list_by_server(server_id).await? {
            let tasks = self.schedules.list_tasks(schedule.id()).await?;
            entries.push(ScheduleEntry { schedule, tasks });
        }
        Ok(entries)
    }

    /// One schedule of a server with its tasks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, and [`DomainError::Forbidden`] without
    /// schedule read permission.
    pub async fn get(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
    ) -> Result<ScheduleEntry, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleRead)
            .await?;
        self.entry(server_id, schedule_id).await
    }

    /// Create a schedule on a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] without schedule create permission, and
    /// [`DomainError::Validation`] for an invalid name, cron field, or time
    /// zone.
    pub async fn create(
        &self,
        actor: &Actor,
        server_id: ServerId,
        new: NewSchedule,
    ) -> Result<ScheduleEntry, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleCreate)
            .await?;

        let schedule = Schedule::new(ScheduleId::new(), server_id, new, self.clock.now())?;
        self.schedules.create(&schedule).await?;
        self.record(
            actor,
            AuditEvent::ServerScheduleCreate,
            server_id,
            &schedule,
        )
        .await?;

        Ok(ScheduleEntry {
            schedule,
            tasks: Vec::new(),
        })
    }

    /// Change a schedule and recompute its next run.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, [`DomainError::Forbidden`] without schedule
    /// update permission, and [`DomainError::Validation`] for invalid changes.
    pub async fn update(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
        changes: ScheduleChanges,
    ) -> Result<ScheduleEntry, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleUpdate)
            .await?;

        let mut entry = self.entry(server_id, schedule_id).await?;
        entry.schedule.update(changes, self.clock.now())?;
        self.schedules.update(&entry.schedule).await?;
        self.record(
            actor,
            AuditEvent::ServerScheduleUpdate,
            server_id,
            &entry.schedule,
        )
        .await?;

        Ok(entry)
    }

    /// Delete a schedule and its tasks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, and [`DomainError::Forbidden`] without
    /// schedule delete permission.
    pub async fn delete(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
    ) -> Result<(), DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleDelete)
            .await?;

        let entry = self.entry(server_id, schedule_id).await?;
        self.schedules.delete(schedule_id).await?;
        self.record(
            actor,
            AuditEvent::ServerScheduleDelete,
            server_id,
            &entry.schedule,
        )
        .await?;
        Ok(())
    }

    /// Run a schedule immediately, regardless of its active flag.
    ///
    /// Records the execute activity event and enqueues the worker job, so the
    /// HTTP layer can answer `202`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, [`DomainError::Forbidden`] without schedule
    /// update permission, and propagates activity or queue storage failures.
    pub async fn run_now(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
    ) -> Result<(), DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleUpdate)
            .await?;
        let entry = self.entry(server_id, schedule_id).await?;
        self.record(
            actor,
            AuditEvent::ServerScheduleExecute,
            server_id,
            &entry.schedule,
        )
        .await?;
        self.jobs
            .enqueue(Job::RunSchedule {
                schedule_id: entry.schedule.id(),
            })
            .await
    }

    /// Add a task to a schedule, shifting later tasks up when the requested
    /// sequence lands before them.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, [`DomainError::Forbidden`] without schedule
    /// update permission or the permission the action requires, and
    /// [`DomainError::Validation`] for an unregistered action, an invalid
    /// payload or offset, a full schedule, or a backup task when the server's
    /// backup limit is zero.
    pub async fn create_task(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
        new: NewTask,
    ) -> Result<ScheduleTask, DomainError> {
        let server = self
            .authorize(actor, server_id, ServerPermission::ScheduleUpdate)
            .await?;
        let entry = self.entry(server_id, schedule_id).await?;
        self.validate_task(actor, &server, &new.action, &new.payload)?;
        if u32::try_from(entry.tasks.len()).unwrap_or(u32::MAX) >= self.task_limit {
            return Err(DomainError::validation(
                "tasks",
                format!("a schedule may hold at most {} tasks", self.task_limit),
            ));
        }

        let next = u32::try_from(entry.tasks.len() + 1).unwrap_or(u32::MAX);
        let sequence = new.sequence.unwrap_or(next).clamp(1, next);
        let task = ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id,
                action: new.action,
                payload: new.payload,
                sequence,
                offset_seconds: new.offset_seconds,
                queued: new.queued,
                continue_on_failure: new.continue_on_failure,
            },
        )?;

        for existing in entry
            .tasks
            .iter()
            .filter(|task| task.sequence() >= sequence)
        {
            let shifted = moved_to(existing, existing.sequence() + 1)?;
            self.schedules.update_task(&shifted).await?;
        }
        self.schedules.create_task(&task).await?;
        self.record_task(
            actor,
            AuditEvent::ServerTaskCreate,
            server_id,
            &entry.schedule,
            &task,
        )
        .await?;

        Ok(task)
    }

    /// Change a task and reorder the schedule when its sequence moves.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server, a schedule
    /// that does not belong to it, or an unknown task; [`DomainError::Forbidden`]
    /// without schedule update permission or the permission the action
    /// requires; and [`DomainError::Validation`] for an unregistered action, an
    /// invalid payload or offset, or a backup task when the server's backup
    /// limit is zero.
    pub async fn update_task(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
        task_id: ScheduleTaskId,
        changes: ScheduleTaskChanges,
    ) -> Result<ScheduleTask, DomainError> {
        let server = self
            .authorize(actor, server_id, ServerPermission::ScheduleUpdate)
            .await?;
        let entry = self.entry(server_id, schedule_id).await?;
        let current = entry
            .tasks
            .iter()
            .find(|task| task.id() == task_id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("task"))?;

        let ScheduleTaskChanges {
            action,
            payload,
            sequence: requested_sequence,
            offset_seconds,
            queued,
            continue_on_failure,
        } = changes;
        let action = action.unwrap_or_else(|| current.action().to_owned());
        let payload = payload.unwrap_or_else(|| current.payload().to_owned());
        self.validate_task(actor, &server, &action, &payload)?;

        let count = u32::try_from(entry.tasks.len()).unwrap_or(u32::MAX).max(1);
        let sequence = requested_sequence
            .unwrap_or(current.sequence())
            .clamp(1, count);
        let mut updated = current.clone();
        updated.update(ScheduleTaskChanges {
            action: Some(action),
            payload: Some(payload),
            sequence: Some(sequence),
            offset_seconds,
            queued,
            continue_on_failure,
        })?;

        if sequence < current.sequence() {
            for other in entry.tasks.iter().filter(|task| {
                task.id() != task_id
                    && task.sequence() >= sequence
                    && task.sequence() < current.sequence()
            }) {
                let shifted = moved_to(other, other.sequence() + 1)?;
                self.schedules.update_task(&shifted).await?;
            }
        } else if sequence > current.sequence() {
            for other in entry.tasks.iter().filter(|task| {
                task.id() != task_id
                    && task.sequence() > current.sequence()
                    && task.sequence() <= sequence
            }) {
                let shifted = moved_to(other, other.sequence() - 1)?;
                self.schedules.update_task(&shifted).await?;
            }
        }
        self.schedules.update_task(&updated).await?;
        self.record_task(
            actor,
            AuditEvent::ServerTaskUpdate,
            server_id,
            &entry.schedule,
            &updated,
        )
        .await?;

        Ok(updated)
    }

    /// Delete a task, shifting later tasks down to close the gap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server, a schedule
    /// that does not belong to it, or an unknown task, and
    /// [`DomainError::Forbidden`] without schedule update permission.
    pub async fn delete_task(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
        task_id: ScheduleTaskId,
    ) -> Result<(), DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleUpdate)
            .await?;
        let entry = self.entry(server_id, schedule_id).await?;
        let current = entry
            .tasks
            .iter()
            .find(|task| task.id() == task_id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("task"))?;

        for other in entry
            .tasks
            .iter()
            .filter(|task| task.sequence() > current.sequence())
        {
            let shifted = moved_to(other, other.sequence() - 1)?;
            self.schedules.update_task(&shifted).await?;
        }
        self.schedules.delete_task(task_id).await?;
        self.record_task(
            actor,
            AuditEvent::ServerTaskDelete,
            server_id,
            &entry.schedule,
            &current,
        )
        .await?;
        Ok(())
    }

    /// Export a schedule and its tasks as a portable document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a schedule
    /// that does not belong to it, and [`DomainError::Forbidden`] without
    /// schedule read permission.
    pub async fn export(
        &self,
        actor: &Actor,
        server_id: ServerId,
        schedule_id: ScheduleId,
    ) -> Result<ScheduleDocument, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleRead)
            .await?;
        let entry = self.entry(server_id, schedule_id).await?;
        Ok(document(&entry))
    }

    /// Import a schedule and its tasks from a portable document.
    ///
    /// Every field and task is validated before anything is stored, so a
    /// rejected document leaves no schedule behind. Task actions resolve
    /// through the registered task types, and each task needs the permission
    /// its action requires.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] without schedule create permission or the
    /// permission a task action requires, and [`DomainError::Validation`] for
    /// a malformed document, invalid cron field, unregistered task action,
    /// invalid task payload, more tasks than the schedule limit, or a backup
    /// task when the server's backup limit is zero.
    pub async fn import(
        &self,
        actor: &Actor,
        server_id: ServerId,
        document: ScheduleDocument,
    ) -> Result<ScheduleEntry, DomainError> {
        let server = self
            .authorize(actor, server_id, ServerPermission::ScheduleCreate)
            .await?;

        if document.version != SCHEDULE_DOCUMENT_VERSION {
            return Err(DomainError::validation(
                "version",
                format!(
                    "unsupported schedule document version {}; expected {SCHEDULE_DOCUMENT_VERSION}",
                    document.version
                ),
            ));
        }
        if u32::try_from(document.tasks.len()).unwrap_or(u32::MAX) > self.task_limit {
            return Err(DomainError::validation(
                "tasks",
                format!("a schedule may hold at most {} tasks", self.task_limit),
            ));
        }

        let schedule = Schedule::new(
            ScheduleId::new(),
            server_id,
            NewSchedule {
                name: document.name,
                minute: document.minute,
                hour: document.hour,
                day_of_month: document.day_of_month,
                month: document.month,
                day_of_week: document.day_of_week,
                timezone: document.timezone,
                active: document.active,
                online_only: document.online_only,
            },
            self.clock.now(),
        )?;

        let mut tasks = Vec::with_capacity(document.tasks.len());
        for (index, task) in document.tasks.into_iter().enumerate() {
            let sequence = u32::try_from(index + 1)
                .map_err(|_| DomainError::validation("tasks", "too many tasks"))?;
            let built = ScheduleTask::new(
                ScheduleTaskId::new(),
                NewScheduleTask {
                    schedule_id: schedule.id(),
                    action: task.action,
                    payload: task.payload,
                    sequence,
                    offset_seconds: task.offset,
                    queued: task.queued,
                    continue_on_failure: task.continue_on_failure,
                },
            )
            .and_then(|built| {
                self.validate_task(actor, &server, built.action(), built.payload())?;
                Ok(built)
            })
            .map_err(|error| task_error(index, error))?;
            tasks.push(built);
        }

        self.schedules.create(&schedule).await?;
        for task in &tasks {
            if let Err(error) = self.schedules.create_task(task).await {
                let _ = self.schedules.delete(schedule.id()).await;
                return Err(error);
            }
        }
        self.record(
            actor,
            AuditEvent::ServerScheduleCreate,
            server_id,
            &schedule,
        )
        .await?;

        Ok(ScheduleEntry { schedule, tasks })
    }

    /// Import a schedule from a document served at an HTTP or HTTPS URL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] without schedule create permission,
    /// [`DomainError::Validation`] for an invalid URL or document, and
    /// [`DomainError::Unavailable`] when the URL cannot be read.
    pub async fn import_from_url(
        &self,
        actor: &Actor,
        server_id: ServerId,
        url: &str,
    ) -> Result<ScheduleEntry, DomainError> {
        self.authorize(actor, server_id, ServerPermission::ScheduleCreate)
            .await?;
        let document = fetch_document(url).await?;
        self.import(actor, server_id, document).await
    }

    async fn authorize(
        &self,
        actor: &Actor,
        server_id: ServerId,
        permission: ServerPermission,
    ) -> Result<Server, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        require_permission(actor, &server, permission)?;
        Ok(server)
    }

    fn validate_task(
        &self,
        actor: &Actor,
        server: &Server,
        action: &str,
        payload: &str,
    ) -> Result<(), DomainError> {
        let permission = self.task_types.required_permission(action, payload)?;
        if action.trim() == "backup" && server.feature_limits().backups() == 0 {
            return Err(DomainError::validation(
                "action",
                "the server backup limit is zero",
            ));
        }
        require_permission(actor, server, permission)
    }

    async fn entry(
        &self,
        server_id: ServerId,
        schedule_id: ScheduleId,
    ) -> Result<ScheduleEntry, DomainError> {
        let schedule = self
            .schedules
            .find_by_id(schedule_id)
            .await?
            .filter(|schedule| schedule.server_id() == server_id)
            .ok_or_else(|| DomainError::not_found("schedule"))?;
        let tasks = self.schedules.list_tasks(schedule.id()).await?;

        Ok(ScheduleEntry { schedule, tasks })
    }

    async fn record(
        &self,
        actor: &Actor,
        event: AuditEvent,
        server_id: ServerId,
        schedule: &Schedule,
    ) -> Result<(), DomainError> {
        let draft = actor
            .audit
            .activity(event, self.clock.now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "schedule": schedule.id().to_string(),
                "name": schedule.name(),
            }));
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    async fn record_task(
        &self,
        actor: &Actor,
        event: AuditEvent,
        server_id: ServerId,
        schedule: &Schedule,
        task: &ScheduleTask,
    ) -> Result<(), DomainError> {
        let draft = actor
            .audit
            .activity(event, self.clock.now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "schedule": schedule.id().to_string(),
                "task": task.id().to_string(),
                "name": schedule.name(),
                "action": task.action(),
            }));
        self.audit.append_activity(&draft).await.map(|_| ())
    }
}

fn require_permission(
    actor: &Actor,
    server: &Server,
    permission: ServerPermission,
) -> Result<(), DomainError> {
    match &actor.server_access {
        Some(access) => access.require(permission),
        None if actor.is_admin || actor.may_act_on(server.owner()) => Ok(()),
        None => Err(DomainError::not_found("server")),
    }
}

fn moved_to(task: &ScheduleTask, sequence: u32) -> Result<ScheduleTask, DomainError> {
    let mut moved = task.clone();
    moved.update(ScheduleTaskChanges {
        sequence: Some(sequence),
        ..ScheduleTaskChanges::default()
    })?;
    Ok(moved)
}
fn document(entry: &ScheduleEntry) -> ScheduleDocument {
    let schedule = &entry.schedule;
    ScheduleDocument {
        version: SCHEDULE_DOCUMENT_VERSION,
        name: schedule.name().to_owned(),
        minute: schedule.minute().to_owned(),
        hour: schedule.hour().to_owned(),
        day_of_month: schedule.day_of_month().to_owned(),
        month: schedule.month().to_owned(),
        day_of_week: schedule.day_of_week().to_owned(),
        timezone: schedule.timezone().to_owned(),
        active: schedule.is_active(),
        online_only: schedule.is_online_only(),
        tasks: entry
            .tasks
            .iter()
            .map(|task| ScheduleTaskDocument {
                action: task.action().to_owned(),
                payload: task.payload().to_owned(),
                offset: task.offset_seconds(),
                queued: task.is_queued(),
                continue_on_failure: task.continue_on_failure(),
            })
            .collect(),
    }
}

async fn fetch_document(url: &str) -> Result<ScheduleDocument, DomainError> {
    let parsed: reqwest::Url = url
        .trim()
        .parse()
        .map_err(|_| DomainError::validation("url", "must be an absolute http or https URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DomainError::validation("url", "must use http or https"));
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|error| DomainError::unavailable(format!("schedule import: {error}")))?;
    let mut response = client
        .get(parsed)
        .send()
        .await
        .map_err(|error| DomainError::unavailable(format!("schedule document URL: {error}")))?;
    if !response.status().is_success() {
        return Err(DomainError::validation(
            "url",
            format!("document URL answered HTTP {}", response.status()),
        ));
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| DomainError::unavailable(format!("schedule document URL: {error}")))?
    {
        if body.len() + chunk.len() > MAX_SCHEDULE_DOCUMENT_BYTES {
            return Err(DomainError::validation("document", "document is too large"));
        }
        body.extend_from_slice(&chunk);
    }

    serde_json::from_slice(&body).map_err(|error| {
        DomainError::validation("document", format!("invalid schedule document: {error}"))
    })
}
