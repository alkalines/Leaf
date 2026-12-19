//! Per-user, per-server notification preferences.

use sea_orm_migration::prelude::*;

/// Creates the `server_notification_preferences` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(ServerNotificationPreferences::Table)
                    .col(
                        ColumnDef::new(ServerNotificationPreferences::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(ServerNotificationPreferences::UserId)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ServerNotificationPreferences::ServerId)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ServerNotificationPreferences::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ux_server_notification_preferences_user_server")
                    .table(ServerNotificationPreferences::Table)
                    .col(ServerNotificationPreferences::UserId)
                    .col(ServerNotificationPreferences::ServerId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(ServerNotificationPreferences::Table)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum ServerNotificationPreferences {
    Table,
    Id,
    UserId,
    ServerId,
    Payload,
}
