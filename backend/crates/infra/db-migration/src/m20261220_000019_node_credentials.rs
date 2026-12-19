//! Node credential and one-time enrollment token columns.

use sea_orm_migration::prelude::*;

/// Adds the encrypted credential and enrollment token columns to `nodes`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for column in [
            ColumnDef::new(Nodes::CredentialCiphertext)
                .text()
                .to_owned(),
            ColumnDef::new(Nodes::CredentialExpiresAt)
                .timestamp_with_time_zone()
                .to_owned(),
            ColumnDef::new(Nodes::EnrollmentTokenCiphertext)
                .text()
                .to_owned(),
            ColumnDef::new(Nodes::EnrollmentTokenExpiresAt)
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
            "enrollment_token_expires_at",
            "enrollment_token_ciphertext",
            "credential_expires_at",
            "credential_ciphertext",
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
    CredentialCiphertext,
    CredentialExpiresAt,
    EnrollmentTokenCiphertext,
    EnrollmentTokenExpiresAt,
}
