//! `PgSessionRepository`: the `device_sessions` table behind the
//! `SessionRepository` port.

use async_trait::async_trait;
use db_entities::session;
use domain_sessions::{DeviceSession, SessionRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::timestamp::{from_db, to_db};

/// Stores device sessions in Postgres.
#[derive(Debug, Clone)]
pub struct PgSessionRepository {
    connection: DatabaseConnection,
}

impl PgSessionRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl SessionRepository for PgSessionRepository {
    async fn create(&self, record: &DeviceSession) -> Result<(), DomainError> {
        to_active(record)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: SessionId) -> Result<Option<DeviceSession>, DomainError> {
        let row = session::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(row.map(to_domain))
    }

    async fn update(&self, record: &DeviceSession) -> Result<(), DomainError> {
        let mut active = to_active(record);
        active.id = sea_orm::Unchanged(record.id().as_uuid());

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: SessionId) -> Result<bool, DomainError> {
        let affected = session::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected > 0)
    }

    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<DeviceSession>, DomainError> {
        let rows = session::Entity::find()
            .filter(session::Column::UserId.eq(user_id.as_uuid()))
            .order_by_desc(session::Column::CreatedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(rows.into_iter().map(to_domain).collect())
    }

    async fn delete_others(
        &self,
        user_id: UserId,
        keep: Option<SessionId>,
    ) -> Result<u64, DomainError> {
        let mut query =
            session::Entity::delete_many().filter(session::Column::UserId.eq(user_id.as_uuid()));

        if let Some(keep) = keep {
            query = query.filter(session::Column::Id.ne(keep.as_uuid()));
        }

        let affected = query
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected)
    }

    async fn delete_by_user(&self, user_id: UserId) -> Result<u64, DomainError> {
        let affected = session::Entity::delete_many()
            .filter(session::Column::UserId.eq(user_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected)
    }
}

fn to_active(record: &DeviceSession) -> session::ActiveModel {
    session::ActiveModel {
        id: Set(record.id().as_uuid()),
        user_id: Set(record.user_id().as_uuid()),
        name: Set(record.name().to_owned()),
        ip: Set(record.ip().map(ToOwned::to_owned)),
        user_agent: Set(record.user_agent().map(ToOwned::to_owned)),
        created_at: Set(to_db(record.created_at())),
        last_active_at: Set(to_db(record.last_active_at())),
        expires_at: Set(to_db(record.expires_at())),
        remember_me: Set(record.remember_me()),
    }
}

fn to_domain(row: session::Model) -> DeviceSession {
    let mut record = DeviceSession::new(
        SessionId::from_uuid(row.id),
        UserId::from_uuid(row.user_id),
        &row.name,
        from_db(row.created_at),
        from_db(row.expires_at),
        row.remember_me,
    )
    .with_client(row.ip, row.user_agent);
    record.touch(from_db(row.last_active_at));

    record
}
