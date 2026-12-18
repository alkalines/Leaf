//! Backfills the `suspended` status for servers already flagged suspended.

use sea_orm_migration::prelude::*;

/// Moves suspended servers from `running` or `stopped` to `suspended`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "update servers set status = 'suspended'
                 where suspended = true and status in ('running', 'stopped')",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("update servers set status = 'stopped' where status = 'suspended'")
            .await?;
        Ok(())
    }
}
