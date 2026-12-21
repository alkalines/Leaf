//! Desired node configuration revisions with their digests and apply status.

use sea_orm_migration::prelude::*;

/// Creates the `node_config_revisions` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(NodeConfigRevisions::Table)
                    .col(
                        ColumnDef::new(NodeConfigRevisions::NodeId)
                            .uuid()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeConfigRevisions::Revision)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeConfigRevisions::Digest)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeConfigRevisions::Document)
                            .json_binary()
                            .not_null(),
                    )
                    .col(ColumnDef::new(NodeConfigRevisions::AppliedRevision).big_integer())
                    .col(
                        ColumnDef::new(NodeConfigRevisions::Status)
                            .text()
                            .not_null(),
                    )
                    .col(ColumnDef::new(NodeConfigRevisions::LastError).text())
                    .col(
                        ColumnDef::new(NodeConfigRevisions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeConfigRevisions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .primary_key(
                        Index::create()
                            .col(NodeConfigRevisions::NodeId)
                            .col(NodeConfigRevisions::Revision),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_node_config_revisions_node")
                            .from(NodeConfigRevisions::Table, NodeConfigRevisions::NodeId)
                            .to(Nodes::Table, Nodes::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(NodeConfigRevisions::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum NodeConfigRevisions {
    Table,
    NodeId,
    Revision,
    Digest,
    Document,
    AppliedRevision,
    Status,
    LastError,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Nodes {
    Table,
    Id,
}
