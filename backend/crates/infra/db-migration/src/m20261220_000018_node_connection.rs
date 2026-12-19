//! Node connection and service columns: scheme, proxy flag, daemon ports,
//! SFTP alias, base directory, upload size, public flag, description, and tags.

use sea_orm_migration::prelude::*;

/// Adds the connection and service fields to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::Scheme)
                .text()
                .not_null()
                .default("https")
                .to_owned(),
            ColumnDef::new(Nodes::BehindProxy)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
            ColumnDef::new(Nodes::DaemonListenPort)
                .integer()
                .not_null()
                .default(8080)
                .to_owned(),
            ColumnDef::new(Nodes::DaemonConnectPort)
                .integer()
                .not_null()
                .default(8080)
                .to_owned(),
            ColumnDef::new(Nodes::DaemonSftpPort)
                .integer()
                .not_null()
                .default(2022)
                .to_owned(),
            ColumnDef::new(Nodes::SftpAlias).text().to_owned(),
            ColumnDef::new(Nodes::BaseDirectory)
                .text()
                .not_null()
                .default("/var/lib/leaf/volumes")
                .to_owned(),
            ColumnDef::new(Nodes::UploadSizeBytes)
                .big_integer()
                .not_null()
                .default(0)
                .to_owned(),
            ColumnDef::new(Nodes::Public)
                .boolean()
                .not_null()
                .default(true)
                .to_owned(),
            ColumnDef::new(Nodes::Description).text().to_owned(),
            ColumnDef::new(Nodes::Tags)
                .json_binary()
                .not_null()
                .default(Expr::val("[]"))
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
            "tags",
            "description",
            "public",
            "upload_size_bytes",
            "base_directory",
            "sftp_alias",
            "daemon_sftp_port",
            "daemon_connect_port",
            "daemon_listen_port",
            "behind_proxy",
            "scheme",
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
    Scheme,
    BehindProxy,
    DaemonListenPort,
    DaemonConnectPort,
    DaemonSftpPort,
    SftpAlias,
    BaseDirectory,
    UploadSizeBytes,
    Public,
    Description,
    Tags,
}
