//! Observed lifecycle and drift columns on `servers`.

use sea_orm_migration::prelude::*;

/// Adds the observed instance and drift records to `servers`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Servers::ObservedInstance)
                .json_binary()
                .to_owned(),
            ColumnDef::new(Servers::Drift).json_binary().to_owned(),
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Servers::Table)
                        .add_column(column)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for name in ["drift", "observed_instance"] {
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
    ObservedInstance,
    Drift,
}
