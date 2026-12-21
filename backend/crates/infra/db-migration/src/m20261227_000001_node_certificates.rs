//! Node certificate expiry and post-quantum key object columns.

use sea_orm_migration::prelude::*;

/// Adds the certificate expiry and signed PQ key object columns to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::CertificateNotAfter)
                .timestamp_with_time_zone()
                .to_owned(),
            ColumnDef::new(Nodes::PqKeyObject).text().to_owned(),
            ColumnDef::new(Nodes::PqKeyExpiresAt)
                .timestamp_with_time_zone()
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
            "pq_key_expires_at",
            "pq_key_object",
            "certificate_not_after",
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
    CertificateNotAfter,
    PqKeyObject,
    PqKeyExpiresAt,
}
