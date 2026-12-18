//! The immutable audit ledger: entries, subjects, chain head, trigger, and
//! legacy backfill.

use db_entities::audit::{audit_chain_head, audit_entry, audit_subject};
use domain_audit::{
    Actor, AuditDraft, AuditEntry, AuditEvent, AuditOutcome, AuditSource, AuditSubject, AuthMethod,
    SubjectType,
};
use leaf_kernel::id::{AuditEntryId, AuditEventId, CorrelationId, UserId};
use sea_orm::entity::prelude::DateTimeUtc;
use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr, Set, Statement};
use sea_orm_migration::prelude::*;
use uuid::Uuid;

/// Creates the audit ledger and backfills the retired `audit_logs` rows.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        create_tables(manager).await?;
        backfill_legacy(manager).await?;
        create_immutability_guard(manager).await?;
        drop_legacy_table(manager).await?;
        apply_grants(manager).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let connection = manager.get_connection();
        for statement in [
            "DROP TRIGGER IF EXISTS audit_subjects_immutable ON audit_subjects",
            "DROP TRIGGER IF EXISTS audit_entries_immutable ON audit_entries",
            "DROP FUNCTION IF EXISTS reject_audit_mutation()",
            "DROP TABLE IF EXISTS audit_subjects",
            "DROP TABLE IF EXISTS audit_entries",
            "DROP TABLE IF EXISTS audit_chain_head",
            "CREATE TABLE audit_logs (
                id uuid PRIMARY KEY,
                payload jsonb NOT NULL,
                kind text NOT NULL,
                actor uuid NULL,
                at timestamp with time zone NOT NULL
            )",
        ] {
            connection.execute_unprepared(statement).await?;
        }
        Ok(())
    }
}

async fn create_tables(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    for statement in [
        "CREATE TABLE audit_entries (
            id uuid PRIMARY KEY,
            event_id uuid NOT NULL UNIQUE,
            sequence bigserial NOT NULL UNIQUE,
            occurred_at timestamp with time zone NOT NULL,
            recorded_at timestamp with time zone NOT NULL,
            category text NOT NULL,
            event text NOT NULL,
            outcome text NOT NULL,
            actor_type text NOT NULL,
            actor_id uuid NULL,
            actor_label text NULL,
            actor_role text NULL,
            auth_method text NULL,
            token_id uuid NULL,
            source text NOT NULL,
            organization_id uuid NULL,
            server_id uuid NULL,
            node_id uuid NULL,
            subject_type text NOT NULL,
            subject_id text NOT NULL,
            subject_label text NULL,
            ip text NULL,
            user_agent text NULL,
            correlation_id uuid NOT NULL,
            intent_id uuid NULL,
            changes jsonb NOT NULL,
            properties jsonb NOT NULL,
            prev_hash bytea NULL,
            hash bytea NOT NULL
        )",
        "CREATE INDEX ix_audit_entries_sequence_desc ON audit_entries (sequence DESC)",
        "CREATE INDEX ix_audit_entries_organization ON audit_entries (organization_id, sequence DESC)",
        "CREATE INDEX ix_audit_entries_actor ON audit_entries (actor_id, sequence DESC)",
        "CREATE INDEX ix_audit_entries_event ON audit_entries (event, sequence DESC)",
        "CREATE INDEX ix_audit_entries_category ON audit_entries (category, sequence DESC)",
        "CREATE INDEX ix_audit_entries_server ON audit_entries (server_id, sequence DESC)",
        "CREATE INDEX ix_audit_entries_node ON audit_entries (node_id, sequence DESC)",
        "CREATE INDEX ix_audit_entries_occurred_at ON audit_entries (occurred_at)",
        "CREATE INDEX ix_audit_entries_intent ON audit_entries (intent_id)",
        "CREATE INDEX ix_audit_entries_correlation ON audit_entries (correlation_id)",
        "CREATE TABLE audit_subjects (
            entry_id uuid NOT NULL REFERENCES audit_entries (id) ON DELETE RESTRICT,
            subject_type text NOT NULL,
            subject_id text NOT NULL,
            subject_label text NULL,
            PRIMARY KEY (entry_id, subject_type, subject_id)
        )",
        "CREATE INDEX ix_audit_subjects_subject ON audit_subjects (subject_type, subject_id)",
        "CREATE TABLE audit_chain_head (
            id integer PRIMARY KEY,
            last_sequence bigint NOT NULL,
            last_hash bytea NULL
        )",
        "INSERT INTO audit_chain_head (id, last_sequence, last_hash) VALUES (1, 0, NULL)",
    ] {
        connection.execute_unprepared(statement).await?;
    }
    Ok(())
}

async fn create_immutability_guard(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    for statement in [
        "CREATE OR REPLACE FUNCTION reject_audit_mutation() RETURNS trigger AS $$
         BEGIN
             RAISE EXCEPTION 'audit ledger is append-only';
         END;
         $$ LANGUAGE plpgsql",
        "CREATE TRIGGER audit_entries_immutable
         BEFORE UPDATE OR DELETE ON audit_entries
         FOR EACH ROW EXECUTE FUNCTION reject_audit_mutation()",
        "CREATE TRIGGER audit_subjects_immutable
         BEFORE UPDATE OR DELETE ON audit_subjects
         FOR EACH ROW EXECUTE FUNCTION reject_audit_mutation()",
    ] {
        connection.execute_unprepared(statement).await?;
    }
    Ok(())
}

async fn drop_legacy_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .get_connection()
        .execute_unprepared("DROP TABLE IF EXISTS audit_logs")
        .await?;
    Ok(())
}

async fn apply_grants(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    for statement in [
        "REVOKE UPDATE, DELETE, TRUNCATE ON audit_entries, audit_subjects FROM PUBLIC",
        "REVOKE UPDATE, DELETE, TRUNCATE ON audit_entries, audit_subjects FROM CURRENT_USER",
        "GRANT SELECT, INSERT ON audit_entries, audit_subjects TO CURRENT_USER",
        "REVOKE UPDATE, DELETE, TRUNCATE ON audit_chain_head FROM PUBLIC",
        "GRANT SELECT, INSERT, UPDATE ON audit_chain_head TO CURRENT_USER",
    ] {
        connection.execute_unprepared(statement).await?;
    }
    Ok(())
}

#[derive(Debug, serde::Deserialize)]
struct LegacyPayload {
    action: String,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    parameters: serde_json::Value,
    #[serde(default)]
    result: String,
    #[serde(default)]
    success: bool,
    #[serde(default)]
    address: Option<String>,
}

async fn backfill_legacy(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let connection = manager.get_connection();
    let query = "SELECT id, payload::text AS payload, kind, actor,
                        to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS at
                 FROM audit_logs
                 ORDER BY at ASC, id ASC";
    let rows = connection
        .query_all_raw(Statement::from_string(
            manager.get_database_backend(),
            query.to_owned(),
        ))
        .await?;

    let mut sequence = 0_u64;
    let mut prev_hash: Option<Vec<u8>> = None;

    for row in rows {
        let id: Uuid = row.try_get("", "id")?;
        let payload_text: String = row.try_get("", "payload")?;
        let kind: String = row.try_get("", "kind")?;
        let actor_id: Option<Uuid> = row.try_get("", "actor")?;
        let at_text: String = row.try_get("", "at")?;
        let occurred_at: jiff::Timestamp = at_text
            .parse()
            .map_err(|error| DbErr::Custom(format!("legacy audit timestamp: {error}")))?;
        let payload: LegacyPayload = serde_json::from_str(&payload_text)
            .map_err(|error| DbErr::Custom(format!("legacy audit payload: {error}")))?;

        let event = match kind.as_str() {
            "admin" => AuditEvent::AdminLegacy,
            "server" => AuditEvent::ServerLegacy,
            "user" => AuditEvent::UserLegacy,
            "login" => AuditEvent::SecurityLegacy,
            "ip" => AuditEvent::IpLegacy,
            "api" => AuditEvent::ApiLegacy,
            _ => AuditEvent::SystemLegacy,
        };
        let outcome = if payload.success {
            AuditOutcome::Success
        } else {
            AuditOutcome::Failure
        };
        let actor = match actor_id {
            Some(user_id) => Actor::user(
                UserId::from_uuid(user_id),
                user_id.to_string(),
                None,
                AuthMethod::Session,
            ),
            None => Actor::anonymous("legacy"),
        };
        let source = if kind == "api" {
            AuditSource::Api
        } else {
            AuditSource::Panel
        };
        let subject = AuditSubject::new(
            SubjectType::Legacy,
            payload.action.clone(),
            payload.subject.clone(),
        )
        .map_err(|error| DbErr::Custom(error.to_string()))?;
        let properties = serde_json::json!({
            "legacy_kind": kind,
            "action": payload.action,
            "subject": payload.subject,
            "parameters": payload.parameters,
            "result": payload.result,
        });

        let draft = AuditDraft::new(event, actor, occurred_at)
            .with_id(AuditEntryId::from_uuid(id))
            .with_event_id(AuditEventId::from_uuid(id))
            .with_outcome(outcome)
            .with_source(source)
            .with_correlation(CorrelationId::from_uuid(id))
            .with_subject(subject)
            .with_client(payload.address, None)
            .with_properties(properties);

        sequence = sequence.saturating_add(1);
        let entry = AuditEntry::new(draft, sequence, occurred_at, prev_hash.clone());
        insert_entry(connection, &entry).await?;
        insert_subjects(connection, &entry).await?;
        prev_hash = Some(entry.hash().to_vec());
    }

    if sequence > 0 {
        audit_chain_head::ActiveModel {
            id: Set(1),
            last_sequence: Set(std::convert::TryFrom::try_from(sequence).unwrap_or(i64::MAX)),
            last_hash: Set(prev_hash),
        }
        .update(connection)
        .await?;
    }

    Ok(())
}

async fn insert_entry(connection: &impl ConnectionTrait, entry: &AuditEntry) -> Result<(), DbErr> {
    let actor = entry.actor();
    let primary = entry.subjects().first();
    let subject_type = primary.map_or(SubjectType::None, AuditSubject::kind);
    let subject_id = primary.map_or("", AuditSubject::id);
    let subject_label = primary.and_then(AuditSubject::label);

    let changes = serde_json::to_value(entry.changes())
        .map_err(|error| DbErr::Custom(format!("audit changes: {error}")))?;

    audit_entry::ActiveModel {
        id: Set(entry.id().as_uuid()),
        event_id: Set(entry.event_id().as_uuid()),
        sequence: Set(std::convert::TryFrom::try_from(entry.sequence()).unwrap_or(i64::MAX)),
        occurred_at: Set(to_db(entry.occurred_at())),
        recorded_at: Set(to_db(entry.recorded_at())),
        category: Set(entry.category().as_str().to_owned()),
        event: Set(entry.event().as_str().to_owned()),
        outcome: Set(entry.outcome().as_str().to_owned()),
        actor_type: Set(actor.kind().to_owned()),
        actor_id: Set(actor.actor_id()),
        actor_label: Set(Some(actor.label().to_owned())),
        actor_role: Set(actor.role().map(str::to_owned)),
        auth_method: Set(actor.auth_method().map(|method| method.as_str().to_owned())),
        token_id: Set(actor.token_id().map(|token| token.as_uuid())),
        source: Set(entry.source().as_str().to_owned()),
        organization_id: Set(entry.organization_id().map(|id| id.as_uuid())),
        server_id: Set(entry.server_id().map(|id| id.as_uuid())),
        node_id: Set(entry.node_id().map(|id| id.as_uuid())),
        subject_type: Set(subject_type.as_str().to_owned()),
        subject_id: Set(subject_id.to_owned()),
        subject_label: Set(subject_label.map(str::to_owned)),
        ip: Set(entry.ip().map(str::to_owned)),
        user_agent: Set(entry.user_agent().map(str::to_owned)),
        correlation_id: Set(entry.correlation_id().as_uuid()),
        intent_id: Set(entry.intent_id().map(|id| id.as_uuid())),
        changes: Set(changes),
        properties: Set(entry.properties().clone()),
        prev_hash: Set(entry.prev_hash().map(<[u8]>::to_vec)),
        hash: Set(entry.hash().to_vec()),
    }
    .insert(connection)
    .await?;

    Ok(())
}

async fn insert_subjects(
    connection: &impl ConnectionTrait,
    entry: &AuditEntry,
) -> Result<(), DbErr> {
    for subject in entry.subjects() {
        audit_subject::ActiveModel {
            entry_id: Set(entry.id().as_uuid()),
            subject_type: Set(subject.kind().as_str().to_owned()),
            subject_id: Set(subject.id().to_owned()),
            subject_label: Set(subject.label().map(str::to_owned)),
        }
        .insert(connection)
        .await?;
    }
    Ok(())
}

fn to_db(instant: jiff::Timestamp) -> sea_orm::entity::prelude::DateTimeWithTimeZone {
    let seconds = instant.as_second();
    let nanos: u32 =
        std::convert::TryFrom::try_from(instant.subsec_nanosecond()).unwrap_or_default();
    DateTimeUtc::from_timestamp(seconds, nanos)
        .unwrap_or_default()
        .fixed_offset()
}
