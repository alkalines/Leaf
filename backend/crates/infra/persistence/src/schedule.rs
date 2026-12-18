//! `PgScheduleRepository`: schedules and their tasks in Postgres.

use async_trait::async_trait;
use db_entities::schedules::{schedule, schedule_task};
use domain_servers::{NewScheduleTask, Schedule, ScheduleRepository, ScheduleTask, StoredSchedule};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ScheduleTaskId, ServerId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::timestamp::{from_db, to_db};

/// Stores schedules and their tasks in Postgres.
#[derive(Debug, Clone)]
pub struct PgScheduleRepository {
    connection: DatabaseConnection,
}

impl PgScheduleRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ScheduleRepository for PgScheduleRepository {
    async fn create(&self, schedule: &Schedule) -> Result<(), DomainError> {
        schedule::ActiveModel {
            id: Set(schedule.id().as_uuid()),
            server_id: Set(schedule.server_id().as_uuid()),
            name: Set(schedule.name().to_owned()),
            minute: Set(schedule.minute().to_owned()),
            hour: Set(schedule.hour().to_owned()),
            day_of_month: Set(schedule.day_of_month().to_owned()),
            month: Set(schedule.month().to_owned()),
            day_of_week: Set(schedule.day_of_week().to_owned()),
            timezone: Set(schedule.timezone().to_owned()),
            active: Set(schedule.is_active()),
            online_only: Set(schedule.is_online_only()),
            processing: Set(schedule.is_processing()),
            next_run_at: Set(to_db(schedule.next_run_at())),
            created_at: Set(to_db(schedule.created_at())),
            updated_at: Set(to_db(schedule.updated_at())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn update(&self, schedule: &Schedule) -> Result<(), DomainError> {
        let existing = schedule::Entity::find_by_id(schedule.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("schedule"))?;

        let mut active: schedule::ActiveModel = existing.into();
        active.name = Set(schedule.name().to_owned());
        active.minute = Set(schedule.minute().to_owned());
        active.hour = Set(schedule.hour().to_owned());
        active.day_of_month = Set(schedule.day_of_month().to_owned());
        active.month = Set(schedule.month().to_owned());
        active.day_of_week = Set(schedule.day_of_week().to_owned());
        active.timezone = Set(schedule.timezone().to_owned());
        active.active = Set(schedule.is_active());
        active.online_only = Set(schedule.is_online_only());
        active.processing = Set(schedule.is_processing());
        active.next_run_at = Set(to_db(schedule.next_run_at()));
        active.updated_at = Set(to_db(schedule.updated_at()));
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: ScheduleId) -> Result<Option<Schedule>, DomainError> {
        let row = schedule::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(row_to_schedule).transpose()
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Schedule>, DomainError> {
        let rows = schedule::Entity::find()
            .filter(schedule::Column::ServerId.eq(server_id.as_uuid()))
            .order_by_asc(schedule::Column::CreatedAt)
            .order_by_asc(schedule::Column::Id)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(row_to_schedule).collect()
    }

    async fn list_due(&self, now: jiff::Timestamp) -> Result<Vec<Schedule>, DomainError> {
        let rows = schedule::Entity::find()
            .filter(schedule::Column::NextRunAt.lte(to_db(now)))
            .order_by_asc(schedule::Column::NextRunAt)
            .order_by_asc(schedule::Column::Id)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(row_to_schedule).collect()
    }

    async fn claim_processing(&self, id: ScheduleId) -> Result<bool, DomainError> {
        let affected = schedule::Entity::update_many()
            .col_expr(
                schedule::Column::Processing,
                sea_orm::sea_query::Expr::value(true),
            )
            .filter(schedule::Column::Id.eq(id.as_uuid()))
            .filter(schedule::Column::Processing.eq(false))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected > 0)
    }

    async fn delete(&self, id: ScheduleId) -> Result<(), DomainError> {
        // The foreign key cascades the schedule's tasks.
        schedule::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn create_task(&self, task: &ScheduleTask) -> Result<(), DomainError> {
        schedule_task::ActiveModel {
            id: Set(task.id().as_uuid()),
            schedule_id: Set(task.schedule_id().as_uuid()),
            action: Set(task.action().to_owned()),
            payload: Set(task.payload().to_owned()),
            sequence: Set(i32::try_from(task.sequence()).unwrap_or(i32::MAX)),
            offset_seconds: Set(i32::try_from(task.offset_seconds()).unwrap_or(i32::MAX)),
            queued: Set(task.is_queued()),
            continue_on_failure: Set(task.continue_on_failure()),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list_tasks(&self, schedule_id: ScheduleId) -> Result<Vec<ScheduleTask>, DomainError> {
        let rows = schedule_task::Entity::find()
            .filter(schedule_task::Column::ScheduleId.eq(schedule_id.as_uuid()))
            .order_by_asc(schedule_task::Column::Sequence)
            .order_by_asc(schedule_task::Column::Id)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(row_to_task).collect()
    }

    async fn update_task(&self, task: &ScheduleTask) -> Result<(), DomainError> {
        let existing = schedule_task::Entity::find_by_id(task.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("task"))?;

        let mut active: schedule_task::ActiveModel = existing.into();
        active.action = Set(task.action().to_owned());
        active.payload = Set(task.payload().to_owned());
        active.sequence = Set(i32::try_from(task.sequence()).unwrap_or(i32::MAX));
        active.offset_seconds = Set(i32::try_from(task.offset_seconds()).unwrap_or(i32::MAX));
        active.queued = Set(task.is_queued());
        active.continue_on_failure = Set(task.continue_on_failure());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete_task(&self, id: ScheduleTaskId) -> Result<(), DomainError> {
        schedule_task::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }
}

fn row_to_schedule(row: schedule::Model) -> Result<Schedule, DomainError> {
    Schedule::restore(StoredSchedule {
        id: ScheduleId::from_uuid(row.id),
        server_id: ServerId::from_uuid(row.server_id),
        name: row.name,
        minute: row.minute,
        hour: row.hour,
        day_of_month: row.day_of_month,
        month: row.month,
        day_of_week: row.day_of_week,
        timezone: row.timezone,
        active: row.active,
        online_only: row.online_only,
        processing: row.processing,
        next_run_at: from_db(row.next_run_at),
        created_at: from_db(row.created_at),
        updated_at: from_db(row.updated_at),
    })
}

fn row_to_task(row: schedule_task::Model) -> Result<ScheduleTask, DomainError> {
    let sequence = u32::try_from(row.sequence)
        .map_err(|_| DomainError::validation("sequence", "out of range"))?;
    let offset_seconds = u32::try_from(row.offset_seconds)
        .map_err(|_| DomainError::validation("offset", "out of range"))?;

    ScheduleTask::new(
        ScheduleTaskId::from_uuid(row.id),
        NewScheduleTask {
            schedule_id: ScheduleId::from_uuid(row.schedule_id),
            action: row.action,
            payload: row.payload,
            sequence,
            offset_seconds,
            queued: row.queued,
            continue_on_failure: row.continue_on_failure,
        },
    )
}
