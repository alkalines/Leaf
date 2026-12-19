//! Backup host records and backup settings.

use sea_orm_migration::prelude::*;

/// Creates the `backup_hosts` and `backup_settings` tables.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(BackupHosts::Table)
                    .col(
                        ColumnDef::new(BackupHosts::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(BackupHosts::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(BackupSettings::Table)
                    .col(
                        ColumnDef::new(BackupSettings::Id)
                            .text()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(BackupSettings::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(BackupSettings::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(BackupHosts::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum BackupHosts {
    Table,
    Id,
    Payload,
}

#[derive(DeriveIden)]
enum BackupSettings {
    Table,
    Id,
    Payload,
}
