//! Drops the retired `distributions` table now that templates carry the
//! distribution fields directly.

use sea_orm::ConnectionTrait;
use sea_orm_migration::prelude::*;

/// Removes `distributions`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS distributions")
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE IF NOT EXISTS distributions (
                    id uuid PRIMARY KEY,
                    payload jsonb NOT NULL
                )",
            )
            .await?;
        Ok(())
    }
}
