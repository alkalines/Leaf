//! Node virtualization kinds and capacity columns.
//!
//! Additive: `kinds`, `memory_total_mb`, and `disk_total_gb` on `nodes`. The
//! capacity columns default to zero (unknown) and `kinds` stays nullable, so
//! existing rows keep the domain defaults: every kind, unknown capacity.
//! Rollback drops the columns without rewriting existing data.

use sea_orm_migration::prelude::*;

/// Adds the node kinds and capacity columns.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Nodes::Table)
                    .add_column(ColumnDef::new(Alias::new("kinds")).json_binary().null())
                    .add_column(
                        ColumnDef::new(Alias::new("memory_total_mb"))
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .add_column(
                        ColumnDef::new(Alias::new("disk_total_gb"))
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in ["kinds", "memory_total_mb", "disk_total_gb"] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Nodes::Table)
                        .drop_column(Alias::new(column))
                        .to_owned(),
                )
                .await?;
        }

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Nodes {
    Table,
}
