//! Allocation alias column.

use sea_orm_migration::prelude::*;

/// Adds `alias` to `allocations`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Allocations::Table)
                    .add_column(ColumnDef::new(Allocations::Alias).text())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Allocations::Table)
                    .drop_column(Allocations::Alias)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum Allocations {
    Table,
    Alias,
}
