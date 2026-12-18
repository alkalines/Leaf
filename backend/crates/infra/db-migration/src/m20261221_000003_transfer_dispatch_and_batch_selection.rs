//! Transfer dispatch marker and batch item selection columns.

use sea_orm_migration::prelude::*;

/// Adds `dispatched_at` to `transfers` and `allocations` and `backups` to
/// `transfer_batch_items`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Transfers::Table)
                    .add_column(ColumnDef::new(Transfers::DispatchedAt).timestamp_with_time_zone())
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(TransferBatchItems::Table)
                    .add_column(
                        ColumnDef::new(TransferBatchItems::Allocations)
                            .json_binary()
                            .not_null()
                            .default(Expr::cust("'[]'::jsonb")),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(TransferBatchItems::Table)
                    .add_column(
                        ColumnDef::new(TransferBatchItems::Backups)
                            .json_binary()
                            .not_null()
                            .default(Expr::cust("'[]'::jsonb")),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in ["backups", "allocations"] {
            manager
                .alter_table(
                    Table::alter()
                        .table(TransferBatchItems::Table)
                        .drop_column(Alias::new(name))
                        .to_owned(),
                )
                .await?;
        }
        manager
            .alter_table(
                Table::alter()
                    .table(Transfers::Table)
                    .drop_column(Transfers::DispatchedAt)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum Transfers {
    Table,
    DispatchedAt,
}

#[derive(DeriveIden)]
enum TransferBatchItems {
    Table,
    Allocations,
    Backups,
}
