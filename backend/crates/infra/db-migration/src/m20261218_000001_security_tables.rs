//! Panel security and tools tables: login codes, user sessions,
//! `VirtAI` settings and overrides, containers, files, SFTP credentials, and installed
//! applications.
//!
//! The `users` table gains the email second factor flag with a default so
//! existing rows remain valid.

use sea_orm_migration::prelude::*;

/// Adds the email second factor column and the security tables.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Alias::new("email_two_factor"))
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .to_owned(),
            )
            .await?;

        for table in [
            "login_codes",
            "user_sessions",
            "virtai_settings",
            "virtai_overrides",
            "server_containers",
            "server_files",
            "sftp_credentials",
            "installed_applications",
        ] {
            aggregate_table(manager, table).await?;
        }

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            "installed_applications",
            "sftp_credentials",
            "server_files",
            "server_containers",
            "virtai_overrides",
            "virtai_settings",
            "user_sessions",
            "login_codes",
        ] {
            manager
                .drop_table(Table::drop().table(Alias::new(table)).to_owned())
                .await?;
        }
        manager
            .alter_table(
                Table::alter()
                    .table(Users::Table)
                    .drop_column(Alias::new("email_two_factor"))
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

async fn aggregate_table(manager: &SchemaManager<'_>, name: &str) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Alias::new(name))
                .col(
                    ColumnDef::new(Alias::new("id"))
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(
                    ColumnDef::new(Alias::new("payload"))
                        .json_binary()
                        .not_null(),
                )
                .to_owned(),
        )
        .await
}

#[derive(DeriveIden)]
enum Users {
    Table,
}
