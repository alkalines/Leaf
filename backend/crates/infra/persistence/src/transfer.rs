//! `PgTransferRepository` and `PgTransferBatchRepository`: server transfers
//! in Postgres.

use async_trait::async_trait;
use db_entities::transfer;
use db_entities::transfer_batch::{batch as batch_row, item as item_row};
use domain_servers::{
    BatchItem, BatchItemStatus, BatchStatus, Transfer, TransferBatch, TransferBatchRepository,
    TransferRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferBatchId, TransferId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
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
        dispatched_at: Set(transfer.dispatched_at().map(to_db)),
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
    if let Some(at) = row.dispatched_at {
        transfer.mark_dispatched(from_db(at));
    }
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

/// Stores batch transfers and their items in Postgres.
#[derive(Debug, Clone)]
pub struct PgTransferBatchRepository {
    connection: DatabaseConnection,
}

impl PgTransferBatchRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    async fn load_items(&self, batch_id: TransferBatchId) -> Result<Vec<BatchItem>, DomainError> {
        let rows = item_row::Entity::find()
            .filter(item_row::Column::BatchId.eq(batch_id.as_uuid()))
            .order_by_asc(item_row::Column::Position)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(row_to_item).collect()
    }
}

#[async_trait]
impl TransferBatchRepository for PgTransferBatchRepository {
    async fn create(&self, batch: &TransferBatch) -> Result<(), DomainError> {
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;
        to_batch_active(batch)
            .insert(&transaction)
            .await
            .map_err(crate::error::from_db_err)?;
        for (position, item) in batch.items().iter().enumerate() {
            item_to_active(batch.id(), position, item)
                .insert(&transaction)
                .await
                .map_err(crate::error::from_db_err)?;
        }
        transaction
            .commit()
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn update(&self, batch: &TransferBatch) -> Result<(), DomainError> {
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;
        to_batch_active(batch)
            .update(&transaction)
            .await
            .map_err(crate::error::from_db_err)?;
        item_row::Entity::delete_many()
            .filter(item_row::Column::BatchId.eq(batch.id().as_uuid()))
            .exec(&transaction)
            .await
            .map_err(crate::error::from_db_err)?;
        for (position, item) in batch.items().iter().enumerate() {
            item_to_active(batch.id(), position, item)
                .insert(&transaction)
                .await
                .map_err(crate::error::from_db_err)?;
        }
        transaction
            .commit()
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: TransferBatchId) -> Result<Option<TransferBatch>, DomainError> {
        let row = batch_row::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let items = self.load_items(id).await?;
        row_to_batch(&row, items).map(Some)
    }

    async fn list(&self) -> Result<Vec<TransferBatch>, DomainError> {
        let rows = batch_row::Entity::find()
            .order_by_asc(batch_row::Column::CreatedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut batches = Vec::with_capacity(rows.len());
        for row in rows {
            let id = TransferBatchId::from_uuid(row.id);
            let items = self.load_items(id).await?;
            batches.push(row_to_batch(&row, items)?);
        }
        Ok(batches)
    }
}

fn to_batch_active(batch: &TransferBatch) -> batch_row::ActiveModel {
    batch_row::ActiveModel {
        id: Set(batch.id().as_uuid()),
        source_node: Set(batch.source_node().as_uuid()),
        target_node: Set(batch.target_node().as_uuid()),
        status: Set(batch.status().as_str().to_owned()),
        created_at: Set(to_db(batch.created_at())),
        finished_at: Set(batch.finished_at().map(to_db)),
    }
}

fn item_to_active(
    batch_id: TransferBatchId,
    position: usize,
    item: &BatchItem,
) -> item_row::ActiveModel {
    item_row::ActiveModel {
        batch_id: Set(batch_id.as_uuid()),
        server_id: Set(item.server_id.as_uuid()),
        position: Set(i32::try_from(position).unwrap_or(i32::MAX)),
        status: Set(item.status.as_str().to_owned()),
        was_running: Set(item.was_running),
        error: Set(item.error.clone()),
        started_at: Set(item.started_at.map(to_db)),
        allocations: Set(serde_json::json!(
            item.allocations
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        )),
        backups: Set(serde_json::json!(item.backups)),
    }
}

fn row_to_item(row: item_row::Model) -> Result<BatchItem, DomainError> {
    let status = match row.status.as_str() {
        "queued" => BatchItemStatus::Queued,
        "stopping" => BatchItemStatus::Stopping,
        "transferring" => BatchItemStatus::Transferring,
        "successful" => BatchItemStatus::Successful,
        "failed" => BatchItemStatus::Failed,
        "cancelled" => BatchItemStatus::Cancelled,
        other => {
            return Err(DomainError::validation(
                "status",
                format!("unknown transfer batch item status `{other}`"),
            ));
        }
    };
    let allocations: Vec<AllocationId> = serde_json::from_value::<Vec<String>>(row.allocations)
        .map_err(|_| DomainError::validation("allocations", "malformed stored allocations"))?
        .into_iter()
        .map(|text| text.parse())
        .collect::<Result<_, _>>()?;
    let backups: Vec<String> = serde_json::from_value(row.backups)
        .map_err(|_| DomainError::validation("backups", "malformed stored backups"))?;
    Ok(BatchItem {
        server_id: ServerId::from_uuid(row.server_id),
        status,
        was_running: row.was_running,
        error: row.error,
        started_at: row.started_at.map(from_db),
        allocations,
        backups,
    })
}

fn row_to_batch(
    row: &batch_row::Model,
    items: Vec<BatchItem>,
) -> Result<TransferBatch, DomainError> {
    let status = match row.status.as_str() {
        "in_progress" => BatchStatus::InProgress,
        "completed" => BatchStatus::Completed,
        "cancelled" => BatchStatus::Cancelled,
        other => {
            return Err(DomainError::validation(
                "status",
                format!("unknown transfer batch status `{other}`"),
            ));
        }
    };
    TransferBatch::restore(
        TransferBatchId::from_uuid(row.id),
        NodeId::from_uuid(row.source_node),
        NodeId::from_uuid(row.target_node),
        items,
        status,
        from_db(row.created_at),
        row.finished_at.map(from_db),
    )
}
