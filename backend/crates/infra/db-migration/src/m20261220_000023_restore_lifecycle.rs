//! Restore lifecycle records.

use sea_orm_migration::prelude::*;

/// Creates the `restore_records` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(RestoreRecords::Table)
                    .col(
                        ColumnDef::new(RestoreRecords::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(RestoreRecords::ServerId).uuid().not_null())
                    .col(
                        ColumnDef::new(RestoreRecords::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(RestoreRecords::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum RestoreRecords {
    Table,
    Id,
    ServerId,
    Payload,
}
