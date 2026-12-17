//! Repairs databases that recorded the web-interface migration before its
//! final columns and table were added.
//!
//! `SeaORM` records a migration as applied and never re-runs it, so a database
//! migrated mid-way through that file is missing `users.avatar`,
//! `users.customization`, and `sso_challenges`. Every statement is
//! idempotent, so a clean database where the base migration already created
//! them is unchanged.

use sea_orm_migration::prelude::*;

/// Applies the missing web-interface schema additively.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for statement in [
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS avatar TEXT",
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS customization JSONB NOT NULL DEFAULT '{}'::jsonb",
            "CREATE TABLE IF NOT EXISTS sso_challenges (key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL, created_at TIMESTAMPTZ NOT NULL)",
        ] {
            manager
                .get_connection()
                .execute_unprepared(statement)
                .await?;
        }

        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // The base migration owns these columns and the table; rolling this
        // repair back must not remove them before the base migration's down.
        Ok(())
    }
}
