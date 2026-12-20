//! Drops the retired operational activity tables after unification into the audit ledger.

use sea_orm::ConnectionTrait;
use sea_orm_migration::prelude::*;

/// Removes `activity_logs` and `activity_subjects`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let connection = manager.get_connection();
        for statement in [
            "DROP TRIGGER IF EXISTS activity_logs_no_update ON activity_logs",
            "DROP FUNCTION IF EXISTS reject_activity_update()",
            "DROP TABLE IF EXISTS activity_subjects",
            "DROP TABLE IF EXISTS activity_logs",
        ] {
            connection.execute_unprepared(statement).await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let connection = manager.get_connection();
        for statement in [
            "CREATE TABLE activity_logs (
                id uuid PRIMARY KEY,
                occurred_at timestamp with time zone NOT NULL,
                event text NOT NULL,
                actor_type text NOT NULL,
                actor_id uuid NULL,
                actor_label text NULL,
                actor_role text NULL,
                auth_method text NULL,
                token_id uuid NULL,
                ip text NULL,
                description text NULL,
                properties jsonb NOT NULL,
                server_id uuid NULL,
                organization_id uuid NULL,
                source text NOT NULL
            )",
            "CREATE INDEX ix_activity_logs_occurred ON activity_logs (occurred_at DESC)",
            "CREATE INDEX ix_activity_logs_server ON activity_logs (server_id, occurred_at DESC)",
            "CREATE INDEX ix_activity_logs_organization ON activity_logs (organization_id, occurred_at DESC)",
            "CREATE INDEX ix_activity_logs_actor ON activity_logs (actor_id, occurred_at DESC)",
            "CREATE INDEX ix_activity_logs_event ON activity_logs (event, occurred_at DESC)",
            "CREATE TABLE activity_subjects (
                entry_id uuid NOT NULL REFERENCES activity_logs (id) ON DELETE CASCADE,
                subject_type text NOT NULL,
                subject_id text NOT NULL,
                subject_label text NULL,
                PRIMARY KEY (entry_id, subject_type, subject_id)
            )",
            "CREATE INDEX ix_activity_subjects_subject ON activity_subjects (subject_type, subject_id)",
            "CREATE OR REPLACE FUNCTION reject_activity_update() RETURNS trigger AS $$
             BEGIN
                 RAISE EXCEPTION 'activity records are append-only';
             END;
             $$ LANGUAGE plpgsql",
            "CREATE TRIGGER activity_logs_no_update
             BEFORE UPDATE ON activity_logs
             FOR EACH ROW EXECUTE FUNCTION reject_activity_update()",
            "REVOKE UPDATE, TRUNCATE ON activity_logs, activity_subjects FROM PUBLIC",
            "REVOKE UPDATE, TRUNCATE ON activity_logs, activity_subjects FROM CURRENT_USER",
            "GRANT SELECT, INSERT, DELETE ON activity_logs, activity_subjects TO CURRENT_USER",
        ] {
            connection.execute_unprepared(statement).await?;
        }
        Ok(())
    }
}
