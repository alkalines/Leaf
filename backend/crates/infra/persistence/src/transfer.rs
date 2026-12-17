//! `PgTransferRepository`: server transfers in Postgres.

use async_trait::async_trait;
use db_entities::transfer;
use domain_servers::{Transfer, TransferRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::timestamp::{from_db, to_db};

/// Stores transfer records in Postgres.
#[derive(Debug, Clone)]
pub struct PgTransferRepository {
    connection: DatabaseConnection,
}

impl PgTransferRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl TransferRepository for PgTransferRepository {
    async fn create(&self, transfer: &Transfer) -> Result<(), DomainError> {
        to_active(transfer)
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn update(&self, transfer: &Transfer) -> Result<(), DomainError> {
        to_active(transfer)
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: TransferId) -> Result<Option<Transfer>, DomainError> {
        transfer::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .map(row_to_transfer)
            .transpose()
    }

    async fn active_for_server(&self, server: ServerId) -> Result<Option<Transfer>, DomainError> {
        transfer::Entity::find()
            .filter(transfer::Column::ServerId.eq(server.as_uuid()))
            .filter(transfer::Column::Status.eq("in_progress"))
            .order_by_desc(transfer::Column::CreatedAt)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .map(row_to_transfer)
            .transpose()
    }

    async fn list(&self) -> Result<Vec<Transfer>, DomainError> {
        transfer::Entity::find()
            .order_by_asc(transfer::Column::CreatedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .into_iter()
            .map(row_to_transfer)
            .collect()
    }
}

fn to_active(transfer: &Transfer) -> transfer::ActiveModel {
    transfer::ActiveModel {
        id: Set(transfer.id().as_uuid()),
        server_id: Set(transfer.server_id().as_uuid()),
        source_node: Set(transfer.source_node().as_uuid()),
        target_node: Set(transfer.target_node().as_uuid()),
        allocations: Set(serde_json::json!(
            transfer
                .allocations()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        )),
        backups: Set(serde_json::json!(transfer.backups())),
        status: Set(transfer.status().as_str().to_owned()),
        error: Set(transfer.error().map(str::to_owned)),
        created_at: Set(to_db(transfer.created_at())),
        finished_at: Set(transfer.finished_at().map(to_db)),
    }
}

fn row_to_transfer(row: transfer::Model) -> Result<Transfer, DomainError> {
    let allocations: Vec<AllocationId> = serde_json::from_value::<Vec<String>>(row.allocations)
        .map_err(|_| DomainError::validation("allocations", "malformed stored allocations"))?
        .into_iter()
        .map(|text| text.parse())
        .collect::<Result<_, _>>()?;
    let backups: Vec<String> = serde_json::from_value(row.backups)
        .map_err(|_| DomainError::validation("backups", "malformed stored backups"))?;
    let mut transfer = Transfer::new(
        TransferId::from_uuid(row.id),
        ServerId::from_uuid(row.server_id),
        NodeId::from_uuid(row.source_node),
        NodeId::from_uuid(row.target_node),
        allocations,
        backups,
        from_db(row.created_at),
    );
    let finished = row
        .finished_at
        .map_or_else(|| from_db(row.created_at), from_db);
    match row.status.as_str() {
        "in_progress" => {}
        "successful" => transfer.succeed(finished),
        "failed" => transfer.fail(row.error.unwrap_or_default(), finished),
        "cancelled" => transfer.cancel(finished),
        other => {
            return Err(DomainError::validation(
                "status",
                format!("unknown transfer status `{other}`"),
            ));
        }
    }
    Ok(transfer)
}
