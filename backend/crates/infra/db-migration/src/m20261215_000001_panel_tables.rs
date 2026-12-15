//! The panel schema: users, nodes, servers, allocations and power actions.
//!
//! The job tables belong to apalis-postgres and are applied by `db-migration`'s
//! binary through that crate's own migrator.

use sea_orm_migration::prelude::*;

/// Creates the panel tables, so `just migrate` on a clean database yields the
/// full schema.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        create_users(manager).await?;
        create_nodes(manager).await?;
        create_servers(manager).await?;
        create_allocations(manager).await?;
        create_power_actions(manager).await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Reverse creation order, so a table never outlives a row that
        // references it. Each table is dropped through its own iden type,
        // because they are distinct Rust types.
        manager
            .drop_table(Table::drop().table(PowerActions::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Allocations::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Servers::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Nodes::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Users::Table).to_owned())
            .await?;

        Ok(())
    }
}

/// `users`: one row per account. The email is unique so an address identifies
/// at most one account, and the hash column never holds a plaintext password.
async fn create_users(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Users::Table)
                .col(ColumnDef::new(Users::Id).uuid().not_null().primary_key())
                .col(
                    ColumnDef::new(Users::Email)
                        .string()
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(Users::PasswordHash).text().not_null())
                .col(ColumnDef::new(Users::IsAdmin).boolean().not_null())
                .col(ColumnDef::new(Users::TotpSecret).text().null())
                .col(ColumnDef::new(Users::PendingTotpSecret).text().null())
                .to_owned(),
        )
        .await
}

/// `nodes`: the name is unique for the same reason the email is.
async fn create_nodes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Nodes::Table)
                .col(ColumnDef::new(Nodes::Id).uuid().not_null().primary_key())
                .col(ColumnDef::new(Nodes::Name).string().not_null().unique_key())
                .col(ColumnDef::new(Nodes::Hostname).string().not_null())
                .col(ColumnDef::new(Nodes::Port).integer().not_null())
                .col(ColumnDef::new(Nodes::Location).string().not_null())
                .col(ColumnDef::new(Nodes::Status).string().not_null())
                .col(
                    ColumnDef::new(Nodes::LastSeen)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(ColumnDef::new(Nodes::CertificateFingerprint).text().null())
                .to_owned(),
        )
        .await
}

/// `servers`: resources are stored as columns and the extras as jsonb, so a
/// provider can add fields without a migration.
async fn create_servers(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Servers::Table)
                .col(ColumnDef::new(Servers::Id).uuid().not_null().primary_key())
                .col(ColumnDef::new(Servers::OwnerId).uuid().not_null())
                .col(ColumnDef::new(Servers::NodeId).uuid().not_null())
                .col(ColumnDef::new(Servers::Name).string().not_null())
                .col(ColumnDef::new(Servers::Kind).string().not_null())
                .col(ColumnDef::new(Servers::Cores).integer().not_null())
                .col(ColumnDef::new(Servers::MemoryMb).big_integer().not_null())
                .col(ColumnDef::new(Servers::DiskGb).big_integer().not_null())
                .col(ColumnDef::new(Servers::Image).string().not_null())
                .col(ColumnDef::new(Servers::Status).string().not_null())
                .col(ColumnDef::new(Servers::ErrorReason).text().null())
                .col(ColumnDef::new(Servers::ProviderId).text().null())
                .col(ColumnDef::new(Servers::Extras).json_binary().not_null())
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_servers_owner")
                        .from(Servers::Table, Servers::OwnerId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Restrict),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_servers_node")
                        .from(Servers::Table, Servers::NodeId)
                        .to(Nodes::Table, Nodes::Id)
                        .on_delete(ForeignKeyAction::Restrict),
                )
                .to_owned(),
        )
        .await
}

/// `allocations`: one row per ip and port on a node. `server_id` is null while
/// the allocation is free, and the unique index keeps a node from handing the
/// same port out twice.
async fn create_allocations(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Allocations::Table)
                .col(
                    ColumnDef::new(Allocations::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(Allocations::NodeId).uuid().not_null())
                .col(ColumnDef::new(Allocations::Ip).string().not_null())
                .col(ColumnDef::new(Allocations::Port).integer().not_null())
                .col(ColumnDef::new(Allocations::ServerId).uuid().null())
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_allocations_node")
                        .from(Allocations::Table, Allocations::NodeId)
                        .to(Nodes::Table, Nodes::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_allocations_server")
                        .from(Allocations::Table, Allocations::ServerId)
                        .to(Servers::Table, Servers::Id)
                        .on_delete(ForeignKeyAction::SetNull),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_index(
            Index::create()
                .name("uq_allocations_node_ip_port")
                .table(Allocations::Table)
                .col(Allocations::NodeId)
                .col(Allocations::Ip)
                .col(Allocations::Port)
                .unique()
                .to_owned(),
        )
        .await
}

/// `power_actions`: append-only history, one row per request and one more per
/// outcome, so a request and its result are both visible.
async fn create_power_actions(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(PowerActions::Table)
                .col(
                    ColumnDef::new(PowerActions::Id)
                        .big_integer()
                        .not_null()
                        .auto_increment()
                        .primary_key(),
                )
                .col(ColumnDef::new(PowerActions::ServerId).uuid().not_null())
                .col(ColumnDef::new(PowerActions::RequestedBy).uuid().not_null())
                .col(ColumnDef::new(PowerActions::Action).string().not_null())
                .col(ColumnDef::new(PowerActions::Status).string().not_null())
                .col(ColumnDef::new(PowerActions::Error).text().null())
                .col(
                    ColumnDef::new(PowerActions::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null()
                        .default(Expr::current_timestamp()),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_power_actions_server")
                        .from(PowerActions::Table, PowerActions::ServerId)
                        .to(Servers::Table, Servers::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_index(
            Index::create()
                .name("ix_power_actions_server")
                .table(PowerActions::Table)
                .col(PowerActions::ServerId)
                .to_owned(),
        )
        .await
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
    Email,
    PasswordHash,
    IsAdmin,
    TotpSecret,
    PendingTotpSecret,
}

#[derive(DeriveIden)]
enum Nodes {
    Table,
    Id,
    Name,
    Hostname,
    Port,
    Location,
    Status,
    LastSeen,
    CertificateFingerprint,
}

#[derive(DeriveIden)]
enum Servers {
    Table,
    Id,
    OwnerId,
    NodeId,
    Name,
    Kind,
    Cores,
    MemoryMb,
    DiskGb,
    Image,
    Status,
    ErrorReason,
    ProviderId,
    Extras,
}

#[derive(DeriveIden)]
enum Allocations {
    Table,
    Id,
    NodeId,
    Ip,
    Port,
    ServerId,
}

#[derive(DeriveIden)]
enum PowerActions {
    Table,
    Id,
    ServerId,
    RequestedBy,
    Action,
    Status,
    Error,
    CreatedAt,
}
