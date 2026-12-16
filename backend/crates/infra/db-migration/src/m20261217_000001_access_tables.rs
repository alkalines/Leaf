//! Access tables: administrative roles, role assignments, and server subusers.
//!
//! Roles store their permission set and node restriction as jsonb so the
//! domain vocabulary stays the single source of truth; assignments and
//! subusers are join rows with explicit foreign keys.

use sea_orm_migration::prelude::*;

/// Creates `roles`, `role_assignments`, and `subusers`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Roles::Table)
                    .col(ColumnDef::new(Roles::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Roles::Name).text().not_null().unique_key())
                    .col(ColumnDef::new(Roles::Payload).json_binary().not_null())
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(RoleAssignments::Table)
                    .col(ColumnDef::new(RoleAssignments::UserId).uuid().not_null())
                    .col(ColumnDef::new(RoleAssignments::RoleId).uuid().not_null())
                    .primary_key(
                        Index::create()
                            .col(RoleAssignments::UserId)
                            .col(RoleAssignments::RoleId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_role_assignments_user")
                            .from(RoleAssignments::Table, RoleAssignments::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_role_assignments_role")
                            .from(RoleAssignments::Table, RoleAssignments::RoleId)
                            .to(Roles::Table, Roles::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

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
        for table in ["subusers", "role_assignments", "roles"] {
            manager
                .drop_table(Table::drop().table(Alias::new(table)).to_owned())
                .await?;
        }

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Roles {
    Table,
    Id,
    Name,
    Payload,
}

#[derive(DeriveIden)]
enum RoleAssignments {
    Table,
    UserId,
    RoleId,
}

#[derive(DeriveIden)]
enum Subusers {
    Table,
    Id,
    ServerId,
    UserId,
    Payload,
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
