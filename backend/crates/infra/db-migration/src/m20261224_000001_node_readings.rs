//! Node resource reading columns updated by the heartbeat.

use sea_orm_migration::prelude::*;

/// Adds CPU, memory, disk, storage pool, and bandwidth readings to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::CpuLoadCenti)
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::MemoryUsedMb)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::DiskUsedGb)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::StoragePools)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
                .to_owned(),
            ColumnDef::new(Nodes::BandwidthRxBytes)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::BandwidthTxBytes)
                .big_integer()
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
            "bandwidth_tx_bytes",
            "bandwidth_rx_bytes",
            "storage_pools",
            "disk_used_gb",
            "memory_used_mb",
            "cpu_load_centi",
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
    CpuLoadCenti,
    MemoryUsedMb,
    DiskUsedGb,
    StoragePools,
    BandwidthRxBytes,
    BandwidthTxBytes,
}
