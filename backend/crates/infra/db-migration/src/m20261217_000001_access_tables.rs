//! Server subusers table.
//!
//! Administrative roles and role assignments are created by the web-interface
//! migration; this migration only adds the server-scoped subuser grants on top
//! of that schema.

use sea_orm_migration::prelude::*;

/// Creates `subusers`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Subusers::Table)
                    .col(ColumnDef::new(Subusers::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Subusers::ServerId).uuid().not_null())
                    .col(ColumnDef::new(Subusers::UserId).uuid().not_null())
                    .col(ColumnDef::new(Subusers::Payload).json_binary().not_null())
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_subusers_server")
                            .from(Subusers::Table, Subusers::ServerId)
                            .to(Servers::Table, Servers::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_subusers_user")
                            .from(Subusers::Table, Subusers::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("uq_subusers_server_user")
                    .table(Subusers::Table)
                    .col(Subusers::ServerId)
                    .col(Subusers::UserId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Subusers::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Servers {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Subusers {
    Table,
    Id,
    ServerId,
    UserId,
    Payload,
}
