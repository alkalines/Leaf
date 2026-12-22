//! Node snapshot inventory columns: reported pools, storage locations, and
//! every instance the node reported.

use sea_orm_migration::prelude::*;

/// Adds the reported inventory and instance columns to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::PoolInventory)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
                .to_owned(),
            ColumnDef::new(Nodes::LocationInventory)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
                .to_owned(),
            ColumnDef::new(Nodes::ReportedInstances)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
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
        for name in ["reported_instances", "location_inventory", "pool_inventory"] {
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
    PoolInventory,
    LocationInventory,
    ReportedInstances,
}
