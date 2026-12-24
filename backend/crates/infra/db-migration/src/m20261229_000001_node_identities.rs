//! Node identity public keys registered by enrollment.

use sea_orm_migration::prelude::*;

/// Creates the `node_identities` table.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(NodeIdentities::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(NodeIdentities::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(NodeIdentities::NodeId).uuid().not_null())
                    .col(
                        ColumnDef::new(NodeIdentities::SigningPublicKey)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeIdentities::KemPublicKey)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeIdentities::Fingerprint)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(NodeIdentities::EnrolledAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(NodeIdentities::RevokedAt).timestamp_with_time_zone())
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("node_identities_node_id_idx")
                    .table(NodeIdentities::Table)
                    .col(NodeIdentities::NodeId)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("node_identities_fingerprint_idx")
                    .table(NodeIdentities::Table)
                    .col(NodeIdentities::Fingerprint)
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(NodeIdentities::Table).to_owned())
            .await
    }
}

#[derive(DeriveIden)]
enum NodeIdentities {
    Table,
    Id,
    NodeId,
    SigningPublicKey,
    KemPublicKey,
    Fingerprint,
    EnrolledAt,
    RevokedAt,
}
