//! Resource and feature limit columns on the servers table.

use sea_orm_migration::prelude::*;

/// Adds the limit columns with their defaults.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, column) in [
            (
                "swap_mb",
                ColumnDef::new(Alias::new("swap_mb"))
                    .big_integer()
                    .not_null()
                    .default(0),
            ),
            (
                "io_weight",
                ColumnDef::new(Alias::new("io_weight"))
                    .integer()
                    .not_null()
                    .default(500),
            ),
            (
                "cpu_percent",
                ColumnDef::new(Alias::new("cpu_percent"))
                    .integer()
                    .not_null()
                    .default(0),
            ),
            (
                "cpu_threads",
                ColumnDef::new(Alias::new("cpu_threads")).text(),
            ),
            (
                "oom_killer",
                ColumnDef::new(Alias::new("oom_killer"))
                    .boolean()
                    .not_null()
                    .default(true),
            ),
            (
                "database_limit",
                ColumnDef::new(Alias::new("database_limit"))
                    .integer()
                    .not_null()
                    .default(0),
            ),
            (
                "allocation_limit",
                ColumnDef::new(Alias::new("allocation_limit"))
                    .integer()
                    .not_null()
                    .default(0),
            ),
            (
                "backup_limit",
                ColumnDef::new(Alias::new("backup_limit"))
                    .integer()
                    .not_null()
                    .default(0),
            ),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Servers::Table)
                        .add_column(column)
                        .to_owned(),
                )
                .await?;
            let _ = name;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in [
            "backup_limit",
            "allocation_limit",
            "database_limit",
            "oom_killer",
            "cpu_threads",
            "cpu_percent",
            "io_weight",
            "swap_mb",
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Servers::Table)
                        .drop_column(Alias::new(name))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Servers {
    Table,
}
