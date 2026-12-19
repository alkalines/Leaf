//! Egg templates, egg variables, and the server-to-egg reference.

use sea_orm_migration::prelude::*;

/// Creates `eggs` and `egg_variables` and adds `servers.egg_id`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Eggs::Table)
                    .col(ColumnDef::new(Eggs::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Eggs::Payload).json_binary().not_null())
                    .col(ColumnDef::new(Eggs::Identifier).text().not_null())
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ux_eggs_identifier")
                    .table(Eggs::Table)
                    .col(Eggs::Identifier)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(EggVariables::Table)
                    .col(
                        ColumnDef::new(EggVariables::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(EggVariables::EggId).uuid().not_null())
                    .col(
                        ColumnDef::new(EggVariables::Payload)
                            .json_binary()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ix_egg_variables_egg_id")
                    .table(EggVariables::Table)
                    .col(EggVariables::EggId)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(Servers::Table)
                    .add_column(ColumnDef::new(Servers::EggId).uuid())
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Servers::Table)
                    .drop_column(Servers::EggId)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(EggVariables::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Eggs::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Eggs {
    Table,
    Id,
    Payload,
    Identifier,
}

#[derive(DeriveIden)]
enum EggVariables {
    Table,
    Id,
    EggId,
    Payload,
}

#[derive(DeriveIden)]
enum Servers {
    Table,
    EggId,
}
