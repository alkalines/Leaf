//! Server metadata columns: short id, external id, icon, install state, and
//! Docker labels.

use sea_orm_migration::prelude::*;

/// Adds the metadata columns to `servers`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Servers::ShortId)
                .text()
                .not_null()
                .default("")
                .to_owned(),
            ColumnDef::new(Servers::ExternalId).text().to_owned(),
            ColumnDef::new(Servers::Icon).text().to_owned(),
            ColumnDef::new(Servers::SkipInstallScripts)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
            ColumnDef::new(Servers::Installed)
                .boolean()
                .not_null()
                .default(true)
                .to_owned(),
            ColumnDef::new(Servers::InstallTime)
                .timestamp_with_time_zone()
                .to_owned(),
            ColumnDef::new(Servers::DockerLabels)
                .json_binary()
                .not_null()
                .default(Expr::current_timestamp())
                .to_owned(),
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
        for name in [
            "docker_labels",
            "install_time",
            "installed",
            "skip_install_scripts",
            "icon",
            "external_id",
            "short_id",
        ] {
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
    ShortId,
    ExternalId,
    Icon,
    SkipInstallScripts,
    Installed,
    InstallTime,
    DockerLabels,
}
