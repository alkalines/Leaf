//! Node CPU capacity and overallocation columns.

use sea_orm_migration::prelude::*;

/// Adds CPU capacity and overallocation percentages to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::CpuCores)
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::CpuOverallocatePercent)
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::MemoryOverallocatePercent)
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::DiskOverallocatePercent)
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Nodes::Table)
                        .add_column(column)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in [
            "disk_overallocate_percent",
            "memory_overallocate_percent",
            "cpu_overallocate_percent",
            "cpu_cores",
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Nodes::Table)
                        .drop_column(Alias::new(name))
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
    CpuCores,
    CpuOverallocatePercent,
    MemoryOverallocatePercent,
    DiskOverallocatePercent,
}
