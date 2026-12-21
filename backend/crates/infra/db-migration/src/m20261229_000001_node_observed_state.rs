//! Observed-state columns on `nodes`: the latest snapshot, its observation
//! time, boot id, revision, and capability snapshot.

use sea_orm_migration::prelude::*;

/// Adds the observed-state columns to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::ObservedState)
                .json_binary()
                .to_owned(),
            ColumnDef::new(Nodes::ObservedAt)
                .timestamp_with_time_zone()
                .to_owned(),
            ColumnDef::new(Nodes::ObservedBootId).text().to_owned(),
            ColumnDef::new(Nodes::ObservedRevision)
                .big_integer()
                .to_owned(),
            ColumnDef::new(Nodes::ObservedCapabilities)
                .json_binary()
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
            "observed_capabilities",
            "observed_revision",
            "observed_boot_id",
            "observed_at",
            "observed_state",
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
    ObservedState,
    ObservedAt,
    ObservedBootId,
    ObservedRevision,
    ObservedCapabilities,
}
