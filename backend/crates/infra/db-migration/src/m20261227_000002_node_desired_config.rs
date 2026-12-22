//! Desired node configuration columns: allowed storage parents, storage
//! locations, data endpoint, and Incus resources.

use sea_orm_migration::prelude::*;

/// Adds the desired configuration columns to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::AllowedStorageParents)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
                .to_owned(),
            ColumnDef::new(Nodes::StorageLocations)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
                .to_owned(),
            ColumnDef::new(Nodes::DataEndpoint)
                .json_binary()
                .not_null()
                .default(Expr::val("{}"))
                .to_owned(),
            ColumnDef::new(Nodes::IncusConfig)
                .json_binary()
                .not_null()
                .default(Expr::val("{}"))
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
            "incus_config",
            "data_endpoint",
            "storage_locations",
            "allowed_storage_parents",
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
    AllowedStorageParents,
    StorageLocations,
    DataEndpoint,
    IncusConfig,
}
