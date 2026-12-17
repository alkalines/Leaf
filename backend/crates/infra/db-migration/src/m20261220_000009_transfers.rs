//! Server transfer records.

use sea_orm_migration::prelude::*;

/// Creates the `transfers` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Transfers::Table)
                    .col(
                        ColumnDef::new(Transfers::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Transfers::ServerId).uuid().not_null())
                    .col(ColumnDef::new(Transfers::SourceNode).uuid().not_null())
                    .col(ColumnDef::new(Transfers::TargetNode).uuid().not_null())
                    .col(
                        ColumnDef::new(Transfers::Allocations)
                            .json_binary()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Transfers::Backups).json_binary().not_null())
                    .col(ColumnDef::new(Transfers::Status).text().not_null())
                    .col(ColumnDef::new(Transfers::Error).text())
                    .col(
                        ColumnDef::new(Transfers::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(Transfers::FinishedAt).timestamp_with_time_zone())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Transfers::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum Transfers {
    Table,
    Id,
    ServerId,
    SourceNode,
    TargetNode,
    Allocations,
    Backups,
    Status,
    Error,
    CreatedAt,
    FinishedAt,
}
