//! Transfer batches and their items.

use sea_orm_migration::prelude::*;

/// Creates the `transfer_batches` and `transfer_batch_items` tables.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(TransferBatches::Table)
                    .col(
                        ColumnDef::new(TransferBatches::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(TransferBatches::SourceNode)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(TransferBatches::TargetNode)
                            .uuid()
                            .not_null(),
                    )
                    .col(ColumnDef::new(TransferBatches::Status).text().not_null())
                    .col(
                        ColumnDef::new(TransferBatches::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(TransferBatches::FinishedAt).timestamp_with_time_zone())
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(TransferBatchItems::Table)
                    .col(
                        ColumnDef::new(TransferBatchItems::BatchId)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(TransferBatchItems::ServerId)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(TransferBatchItems::Position)
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(TransferBatchItems::Status).text().not_null())
                    .col(
                        ColumnDef::new(TransferBatchItems::WasRunning)
                            .boolean()
                            .not_null(),
                    )
                    .col(ColumnDef::new(TransferBatchItems::Error).text())
                    .col(ColumnDef::new(TransferBatchItems::StartedAt).timestamp_with_time_zone())
                    .primary_key(
                        Index::create()
                            .col(TransferBatchItems::BatchId)
                            .col(TransferBatchItems::ServerId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_transfer_batch_items_batch")
                            .from(TransferBatchItems::Table, TransferBatchItems::BatchId)
                            .to(TransferBatches::Table, TransferBatches::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(TransferBatchItems::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(TransferBatches::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum TransferBatches {
    Table,
    Id,
    SourceNode,
    TargetNode,
    Status,
    CreatedAt,
    FinishedAt,
}

#[derive(DeriveIden)]
enum TransferBatchItems {
    Table,
    BatchId,
    ServerId,
    Position,
    Status,
    WasRunning,
    Error,
    StartedAt,
}
