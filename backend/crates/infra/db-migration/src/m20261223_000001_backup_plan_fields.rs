//! Backfill backup plan payloads with the scheme, priorities, speed limit,
//! chain rotation counts, and host target added to the aggregate.

use sea_orm_migration::prelude::*;

/// Backfills the new backup plan fields in existing payloads.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"UPDATE backup_plans
SET payload = payload || '{"scheme":"always_full","chain_rotation":null,"incremental_rotation":null,"process_priority":"normal","io_priority":"normal","io_speed_limit":0,"host_id":null}'::jsonb
WHERE NOT (payload ? 'scheme')"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r"UPDATE backup_plans
SET payload = payload - 'scheme' - 'chain_rotation' - 'incremental_rotation' - 'process_priority' - 'io_priority' - 'io_speed_limit' - 'host_id'",
            )
            .await?;
        Ok(())
    }
}
