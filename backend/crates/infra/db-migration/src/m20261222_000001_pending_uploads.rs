//! Pending S3 multipart upload records.

use sea_orm_migration::prelude::*;

/// Creates the `pending_uploads` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(PendingUploads::Table)
                    .col(
                        ColumnDef::new(PendingUploads::BackupId)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(PendingUploads::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(PendingUploads::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum PendingUploads {
    Table,
    BackupId,
    Payload,
}
