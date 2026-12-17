//! Allocation attribute columns.

use sea_orm_migration::prelude::*;

/// Adds notes, primary, locked, and show-port to `allocations`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Allocations::Notes)
                .text()
                .not_null()
                .default("")
                .to_owned(),
            ColumnDef::new(Allocations::Primary)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
            ColumnDef::new(Allocations::Locked)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
            ColumnDef::new(Allocations::ShowPort)
                .boolean()
                .not_null()
                .default(true)
                .to_owned(),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Allocations::Table)
                        .add_column(column)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in ["show_port", "locked", "primary", "notes"] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Allocations::Table)
                        .drop_column(Alias::new(name))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Allocations {
    Table,
    Notes,
    Primary,
    Locked,
    ShowPort,
}
