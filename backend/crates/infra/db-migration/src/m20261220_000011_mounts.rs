//! Mounts and their associations.

use sea_orm_migration::prelude::*;

/// Creates the `mounts` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Mounts::Table)
                    .col(ColumnDef::new(Mounts::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Mounts::Name).text().not_null())
                    .col(ColumnDef::new(Mounts::Payload).json_binary().not_null())
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ux_mounts_name")
                    .table(Mounts::Table)
                    .col(Mounts::Name)
                    .unique()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Mounts::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum Mounts {
    Table,
    Id,
    Name,
    Payload,
}
