//! `ScheduleService`: per-server cron schedules and their task lists.

use std::sync::Arc;

use app_operations::{ActivityDraft, ActivitySink};
use domain_access::ServerPermission;
use domain_servers::{
    NewSchedule, Schedule, ScheduleChanges, ScheduleRepository, ScheduleTask, ServerRepository,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ServerId};

use crate::Actor;

/// One schedule together with its ordered tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEntry {
    /// The schedule.
    pub schedule: Schedule,
    /// Its tasks in sequence order.
    pub tasks: Vec<ScheduleTask>,
}

/// Schedule CRUD use cases.
pub struct ScheduleService {
    schedules: Arc<dyn ScheduleRepository>,
    servers: Arc<dyn ServerRepository>,
    activity: Arc<dyn ActivitySink>,
    clock: Arc<dyn Clock>,
}

impl ScheduleService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        schedules: Arc<dyn ScheduleRepository>,
        servers: Arc<dyn ServerRepository>,
        activity: Arc<dyn ActivitySink>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            schedules,
            servers,
            activity,
            clock,
        }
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
        self.record(actor, "server:schedule.create", server_id, &schedule)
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
        self.record(actor, "server:schedule.update", server_id, &entry.schedule)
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
        self.record(actor, "server:schedule.delete", server_id, &entry.schedule)
            .await?;
        Ok(())
    }

    async fn authorize(
        &self,
        actor: &Actor,
        server_id: ServerId,
        permission: ServerPermission,
    ) -> Result<(), DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;

        match &actor.server_access {
            Some(access) => access.require(permission),
            None if actor.is_admin || actor.may_act_on(server.owner()) => Ok(()),
            None => Err(DomainError::not_found("server")),
        }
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
        event: &str,
        server_id: ServerId,
        schedule: &Schedule,
    ) -> Result<(), DomainError> {
        self.activity
            .record(
                ActivityDraft::new(
                    event,
                    vec![app_operations::ActivitySubject::server(server_id)],
                )
                .with_actor(actor.user_id)
                .with_properties(serde_json::json!({
                    "schedule": schedule.id().to_string(),
                    "name": schedule.name(),
                })),
            )
            .await
    }
}
