//! Adds the pending 2FA secret to `users`.
//!
//! Activation stores a secret before the user proves they can read codes from
//! it; keeping it in its own column is what lets a login tell an active second
//! factor from a pending one.

use sea_orm_migration::prelude::*;

/// Adds `users.pending_totp_secret`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(ColumnDef::new(Users::PendingTotpSecret).text().null())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Users::Table)
                    .drop_column(Users::PendingTotpSecret)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    PendingTotpSecret,
}
