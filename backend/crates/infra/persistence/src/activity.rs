//! `PgActivityRepository`: the append-only `activity_logs` and
//! `activity_subjects` tables behind the `ActivityRepository` port.

use async_trait::async_trait;
use db_entities::activity::{activity_log, activity_subject};
use domain_operations::{
    ActivityFilter, ActivityId, ActivityRecord, ActivityRepository, ActivitySubject,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, Set, TransactionTrait,
};

use crate::timestamp::{from_db, to_db};

/// Stores activity records in Postgres.
#[derive(Debug, Clone)]
pub struct PgActivityRepository {
    connection: DatabaseConnection,
}

impl PgActivityRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ActivityRepository for PgActivityRepository {
    async fn append(&self, record: &ActivityRecord) -> Result<(), DomainError> {
        activity_log::ActiveModel {
            id: Set(record.id().as_uuid()),
            event: Set(record.event().to_owned()),
            at: Set(to_db(record.at())),
            actor: Set(record.actor().map(|actor| actor.as_uuid())),
            ip: Set(record.ip().to_string()),
            description: Set(record.description().map(str::to_owned)),
            properties: Set(record.properties().clone()),
            access_token: Set(record.access_token().map(|token| token.as_uuid())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        for subject in record.subjects() {
            activity_subject::ActiveModel {
                activity_id: Set(record.id().as_uuid()),
                kind: Set(subject.kind().as_str().to_owned()),
                subject_id: Set(subject.id().to_owned()),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }

    async fn list(&self, filter: &ActivityFilter) -> Result<Vec<ActivityRecord>, DomainError> {
        let mut query = activity_log::Entity::find();
        if let Some(actor) = filter.actor {
            query = query.filter(activity_log::Column::Actor.eq(actor.as_uuid()));
        }
        if let Some(event) = &filter.event {
            query = query.filter(activity_log::Column::Event.eq(event.clone()));
        }
        if let Some(from) = filter.from {
            query = query.filter(activity_log::Column::At.gte(to_db(from)));
        }
        if let Some(to) = filter.to {
            query = query.filter(activity_log::Column::At.lte(to_db(to)));
        }
        if let Some(subject) = &filter.subject {
            let matching = activity_subject::Entity::find()
                .filter(activity_subject::Column::Kind.eq(subject.kind().as_str()))
                .filter(activity_subject::Column::SubjectId.eq(subject.id().to_owned()))
                .all(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            let ids: Vec<uuid::Uuid> = matching.iter().map(|row| row.activity_id).collect();
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            query = query.filter(activity_log::Column::Id.is_in(ids));
        }

        let rows = query
            .order_by_asc(activity_log::Column::At)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            let subjects = activity_subject::Entity::find()
                .filter(activity_subject::Column::ActivityId.eq(row.id))
                .all(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            records.push(row_to_record(row, &subjects)?);
        }
        Ok(records)
    }

    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;
        transaction
            .execute_unprepared("set local leaf.activity_prune = 'on'")
            .await
            .map_err(crate::error::from_db_err)?;
        let result = activity_log::Entity::delete_many()
            .filter(activity_log::Column::At.lt(to_db(cutoff)))
            .exec(&transaction)
            .await
            .map_err(crate::error::from_db_err)?;
        transaction
            .commit()
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(result.rows_affected)
    }
}

fn row_to_record(
    row: activity_log::Model,
    subjects: &[activity_subject::Model],
) -> Result<ActivityRecord, DomainError> {
    let actor = row.actor.map(UserId::from_uuid);
    let ip = row
        .ip
        .parse()
        .map_err(|_| DomainError::validation("ip", "malformed address"))?;
    let access_token = row.access_token.map(ApiKeyId::from_uuid);
    let subjects = subjects
        .iter()
        .map(|subject| ActivitySubject::new(&subject.kind, subject.subject_id.clone()))
        .collect::<Result<Vec<_>, _>>()?;
    ActivityRecord::new(
        ActivityId::from_uuid(row.id),
        row.event,
        from_db(row.at),
        actor,
        ip,
        row.description,
        row.properties,
        access_token,
        subjects,
    )
}
