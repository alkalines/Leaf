//! `VirtAI` and server-tools tables: settings, overrides, containers, files,
//! SFTP credentials, and installed applications.
//!
//! Authentication and device sessions live in the web-interface schema; this
//! migration only adds the parity-specific server tooling tables.

use sea_orm_migration::prelude::*;

/// Creates the `VirtAI` and server-tools tables.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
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
        ] {
            manager
                .drop_table(Table::drop().table(Alias::new(table)).to_owned())
                .await?;
        }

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
