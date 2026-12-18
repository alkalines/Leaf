//! Database-backed tests for the audit ledger, its migration, and its chain.

#![cfg(feature = "db-tests")]

use std::sync::Arc;

use domain_audit::{
    ActivityDraft, Actor, AuditContract, AuditDraft, AuditEvent, AuditQuery, AuditRepository,
    AuditScope, AuditSink, AuditUnitOfWork, AuthMethod,
};
use leaf_kernel::id::{ServerId, UserId};
use persistence::{PgAuditRepository, PgAuditSink, PgAuditUnitOfWork};
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Statement, TransactionTrait};
use sea_orm_migration::SchemaManager;
use sea_orm_migration::prelude::MigrationTrait;
use serde_json::json;
use uuid::Uuid;

const CONTRACT_LOCK: i64 = 8_412_119;

async fn connect_locked() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is set by `just test-db`");
    let connection = Database::connect(&url)
        .await
        .expect("the dev database accepts connections");
    connection
        .execute_unprepared(&format!("SELECT pg_advisory_lock({CONTRACT_LOCK})"))
        .await
        .expect("taking the contract lock");
    connection
}

/// Empty the ledger despite the append-only grants and trigger.
async fn clear_audit(connection: &DatabaseConnection) {
    connection
        .execute_unprepared(
            "GRANT TRUNCATE ON audit_entries, audit_subjects, audit_chain_head, activity_logs, activity_subjects TO CURRENT_USER",
        )
        .await
        .expect("grant truncate");
    connection
        .execute_unprepared(
            "TRUNCATE audit_entries, audit_subjects, audit_chain_head, activity_logs, activity_subjects",
        )
        .await
        .expect("truncate audit tables");
    connection
        .execute_unprepared(
            "INSERT INTO audit_chain_head (id, last_sequence, last_hash) VALUES (1, 0, NULL)",
        )
        .await
        .expect("seed chain head");
    connection
        .execute_unprepared(
            "REVOKE TRUNCATE ON audit_entries, audit_subjects, audit_chain_head, activity_logs, activity_subjects FROM CURRENT_USER",
        )
        .await
        .expect("revoke truncate");
}

fn contract(connection: &DatabaseConnection) -> AuditContract {
    AuditContract {
        repository: Arc::new(PgAuditRepository::new(connection.clone())),
        sink: Arc::new(PgAuditSink::new(connection.clone())),
        unit_of_work: Arc::new(PgAuditUnitOfWork::new(connection.clone())),
    }
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

fn actor() -> Actor {
    Actor::user(
        UserId::new(),
        "admin@example.test",
        Some("root admin"),
        AuthMethod::Session,
    )
}

#[tokio::test]
async fn pg_audit_repository_honours_the_contract() {
    let connection = connect_locked().await;
    domain_audit::run_contract(|| {
        let connection = connection.clone();
        async move {
            clear_audit(&connection).await;
            contract(&connection)
        }
    })
    .await;
}

#[tokio::test]
async fn audit_ledger_rejects_updates_and_deletes() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = PgAuditRepository::new(connection.clone());
    let entry = repository
        .append(
            &AuditDraft::new(AuditEvent::ServerCreated, actor(), at(10))
                .with_server(ServerId::new()),
        )
        .await
        .expect("append succeeds");

    let update = connection
        .execute_unprepared(&format!(
            "UPDATE audit_entries SET properties = '{{\"tampered\":true}}'::jsonb WHERE id = '{}'",
            entry.id()
        ))
        .await;
    assert!(update.is_err(), "an update must be rejected");

    let delete = connection
        .execute_unprepared(&format!(
            "DELETE FROM audit_entries WHERE id = '{}'",
            entry.id()
        ))
        .await;
    assert!(delete.is_err(), "a delete must be rejected");

    let stored = repository
        .find_by_id(entry.id())
        .await
        .expect("find succeeds")
        .expect("entry remains");
    assert_eq!(stored, entry);
}

#[tokio::test]
async fn integrity_reports_the_first_altered_entry() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = PgAuditRepository::new(connection.clone());
    let actor = actor();
    for second in 10..=30 {
        repository
            .append(&AuditDraft::new(
                AuditEvent::ServerUpdated,
                actor.clone(),
                at(second),
            ))
            .await
            .expect("append succeeds");
    }

    connection
        .execute_unprepared("ALTER TABLE audit_entries DISABLE TRIGGER audit_entries_immutable")
        .await
        .expect("disable trigger");
    connection
        .execute_unprepared("GRANT UPDATE ON audit_entries TO CURRENT_USER")
        .await
        .expect("grant update");
    let tampered = connection
        .execute_unprepared(
            "UPDATE audit_entries SET properties = '{\"tampered\":true}'::jsonb WHERE sequence = 2",
        )
        .await;
    connection
        .execute_unprepared("REVOKE UPDATE ON audit_entries FROM CURRENT_USER")
        .await
        .expect("revoke update");
    connection
        .execute_unprepared("ALTER TABLE audit_entries ENABLE TRIGGER audit_entries_immutable")
        .await
        .expect("enable trigger");
    tampered.expect("tamper update");

    let report = repository
        .verify_integrity()
        .await
        .expect("verify succeeds");
    assert!(!report.is_valid());
    assert_eq!(report.first_broken_sequence(), Some(2));
}

#[tokio::test]
async fn integrity_reports_the_first_entry_after_a_removal() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = PgAuditRepository::new(connection.clone());
    let actor = actor();
    for second in 10..=30 {
        repository
            .append(&AuditDraft::new(
                AuditEvent::ServerUpdated,
                actor.clone(),
                at(second),
            ))
            .await
            .expect("append succeeds");
    }

    connection
        .execute_unprepared("ALTER TABLE audit_entries DISABLE TRIGGER audit_entries_immutable")
        .await
        .expect("disable trigger");
    connection
        .execute_unprepared("GRANT DELETE ON audit_entries TO CURRENT_USER")
        .await
        .expect("grant delete");
    let removed = connection
        .execute_unprepared("DELETE FROM audit_entries WHERE sequence = 2")
        .await;
    connection
        .execute_unprepared("REVOKE DELETE ON audit_entries FROM CURRENT_USER")
        .await
        .expect("revoke delete");
    connection
        .execute_unprepared("ALTER TABLE audit_entries ENABLE TRIGGER audit_entries_immutable")
        .await
        .expect("enable trigger");
    removed.expect("removal update");

    let report = repository
        .verify_integrity()
        .await
        .expect("verify succeeds");
    assert!(!report.is_valid());
    assert_eq!(report.first_broken_sequence(), Some(3));
}

#[tokio::test]
async fn concurrent_appends_serialize_on_the_head() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = Arc::new(PgAuditRepository::new(connection.clone()));
    let actor = actor();
    let first = AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(10));
    let second = AuditDraft::new(AuditEvent::ServerUpdated, actor, at(20));

    let (first_result, second_result) =
        tokio::join!(repository.append(&first), repository.append(&second));
    let first_entry = first_result.expect("first append");
    let second_entry = second_result.expect("second append");

    let mut sequences = [first_entry.sequence(), second_entry.sequence()];
    sequences.sort_unstable();
    assert_eq!(sequences, [1, 2]);

    let report = repository
        .verify_integrity()
        .await
        .expect("verify succeeds");
    assert!(report.is_valid(), "{report:?}");
}

#[tokio::test]
async fn concurrent_duplicate_event_ids_append_once() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = Arc::new(PgAuditRepository::new(connection.clone()));
    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor(), at(10));

    let (first, second) = tokio::join!(repository.append(&draft), repository.append(&draft));
    let first = first.expect("first append");
    let second = second.expect("second append");
    assert_eq!(first.id(), second.id());
    assert_eq!(first.sequence(), second.sequence());

    let page = repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query succeeds");
    assert_eq!(page.entries().len(), 1);
}

#[tokio::test]
async fn paging_stays_stable_while_appending() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let repository = PgAuditRepository::new(connection.clone());
    let actor = actor();
    for second in [10, 20, 30] {
        repository
            .append(&AuditDraft::new(
                AuditEvent::ServerUpdated,
                actor.clone(),
                at(second),
            ))
            .await
            .expect("append succeeds");
    }

    let scope = AuditScope::Global {
        allowed_nodes: None,
    };
    let mut query = AuditQuery::new();
    query.limit = 2;
    let page = repository.query(&query, &scope).await.expect("first page");
    assert_eq!(page.entries().len(), 2);
    assert_eq!(page.entries()[0].sequence(), 3);
    assert_eq!(page.entries()[1].sequence(), 2);
    let cursor = page.next_cursor().expect("next cursor");

    repository
        .append(&AuditDraft::new(AuditEvent::ServerUpdated, actor, at(40)))
        .await
        .expect("append succeeds");

    let mut next = AuditQuery::new();
    next.limit = 2;
    next.cursor = Some(cursor);
    let page = repository.query(&next, &scope).await.expect("next page");
    assert_eq!(page.entries().len(), 1);
    assert_eq!(page.entries()[0].sequence(), 1);
    assert_eq!(page.next_cursor(), None);
}

#[tokio::test]
async fn audit_migration_backfills_legacy_rows_and_rejects_mutation() {
    let connection = connect_locked().await;
    let transaction = connection.begin().await.expect("begin");
    let schema = format!("audit_migration_{}", Uuid::new_v4().simple());
    transaction
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("create schema");
    transaction
        .execute_unprepared(&format!("SET LOCAL search_path TO {schema}"))
        .await
        .expect("search path");
    transaction
        .execute_unprepared(
            "CREATE TABLE audit_logs (
                id uuid PRIMARY KEY,
                payload jsonb NOT NULL,
                kind text NOT NULL,
                actor uuid NULL,
                at timestamp with time zone NOT NULL
            )",
        )
        .await
        .expect("legacy table");

    let id = Uuid::now_v7();
    let actor_id = Uuid::now_v7();
    let payload = json!({
        "id": id,
        "kind": "admin",
        "actor": actor_id,
        "action": "settings.update",
        "subject": "panel",
        "parameters": { "site_name": "Leaf" },
        "result": "ok",
        "success": true,
        "address": "203.0.113.9",
        "at": "2026-12-15T10:00:00Z"
    });
    transaction
        .execute_unprepared(&format!(
            "INSERT INTO audit_logs (id, payload, kind, actor, at) VALUES ('{id}', '{}'::jsonb, 'admin', '{actor_id}', '2026-12-15T10:00:00Z')",
            payload.to_string().replace('\'', "''")
        ))
        .await
        .expect("insert legacy row");

    {
        let manager = SchemaManager::new(&transaction);
        db_migration::m20261220_000001_audit_ledger::Migration
            .up(&manager)
            .await
            .expect("migration up");
    }

    let row = transaction
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT event, outcome, properties->>'action' AS action, actor_id FROM audit_entries"
                .to_owned(),
        ))
        .await
        .expect("query entry")
        .expect("legacy entry exists");
    let event: String = row.try_get("", "event").expect("event");
    assert_eq!(event, "admin.legacy");
    let outcome: String = row.try_get("", "outcome").expect("outcome");
    assert_eq!(outcome, "success");
    let action: String = row.try_get("", "action").expect("action");
    assert_eq!(action, "settings.update");
    let actor: Option<Uuid> = row.try_get("", "actor_id").expect("actor id");
    assert_eq!(actor, Some(actor_id));

    let head = transaction
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT last_sequence FROM audit_chain_head WHERE id = 1".to_owned(),
        ))
        .await
        .expect("query head")
        .expect("head exists");
    let last_sequence: i64 = head.try_get("", "last_sequence").expect("last sequence");
    assert_eq!(last_sequence, 1);

    let update = transaction
        .execute_unprepared("UPDATE audit_entries SET properties = '{}'::jsonb")
        .await;
    assert!(update.is_err(), "update must be rejected");
    let delete = transaction
        .execute_unprepared("DELETE FROM audit_entries")
        .await;
    assert!(delete.is_err(), "delete must be rejected");

    transaction.rollback().await.expect("rollback");
}

#[tokio::test]
async fn audit_sink_commits_audit_and_activity_together() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let sink = PgAuditSink::new(connection.clone());
    let actor = actor();
    let server = ServerId::new();
    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(10))
        .with_server(server)
        .with_subject(domain_audit::AuditSubject::server(
            server,
            Some("web-1".to_owned()),
        ));
    let activity = ActivityDraft::new(AuditEvent::ServerPowerStart, Some(actor.clone()), at(10))
        .with_server(server)
        .with_subject(domain_audit::AuditSubject::server(server, None))
        .with_properties(json!({ "action": "start" }));

    let entry = sink
        .append_with_activity(&draft, Some(&activity))
        .await
        .expect("append succeeds");
    assert_eq!(entry.id(), draft.id());

    let row = connection
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT
                (SELECT count(*) FROM audit_entries)::bigint AS audits,
                (SELECT count(*) FROM activity_logs)::bigint AS activities,
                (SELECT count(*) FROM activity_subjects)::bigint AS activity_subjects,
                (SELECT event FROM activity_logs LIMIT 1) AS event,
                (SELECT actor_id FROM activity_logs LIMIT 1) AS actor_id,
                (SELECT server_id FROM activity_logs LIMIT 1) AS server_id"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    let audits: i64 = row.try_get("", "audits").expect("audits");
    let activities: i64 = row.try_get("", "activities").expect("activities");
    let activity_subjects: i64 = row
        .try_get("", "activity_subjects")
        .expect("activity subjects");
    let event: String = row.try_get("", "event").expect("event");
    let actor_id: Option<Uuid> = row.try_get("", "actor_id").expect("actor id");
    let server_id: Option<Uuid> = row.try_get("", "server_id").expect("server id");
    assert_eq!(audits, 1);
    assert_eq!(activities, 1);
    assert_eq!(activity_subjects, 1);
    assert_eq!(event, "server:power.start");
    assert_eq!(
        actor_id,
        Some(actor.user_id().expect("user actor").as_uuid())
    );
    assert_eq!(server_id, Some(server.as_uuid()));
}

#[tokio::test]
async fn audit_failure_rolls_back_the_activity_mirror() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let sink = PgAuditSink::new(connection.clone());
    let server = ServerId::new();
    let subject = domain_audit::AuditSubject::server(server, None);
    let bad = AuditDraft::new(AuditEvent::ServerCreated, actor(), at(10))
        .with_subject(subject.clone())
        .with_subject(subject);
    let activity =
        ActivityDraft::new(AuditEvent::ServerPowerStart, None, at(10)).with_server(server);

    let result = sink.append_with_activity(&bad, Some(&activity)).await;
    assert!(
        result.is_err(),
        "duplicate subjects must fail the audit insert"
    );

    let row = connection
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT
                (SELECT count(*) FROM audit_entries)::bigint AS audits,
                (SELECT count(*) FROM activity_logs)::bigint AS activities,
                (SELECT count(*) FROM activity_subjects)::bigint AS activity_subjects"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    let audits: i64 = row.try_get("", "audits").expect("audits");
    let activities: i64 = row.try_get("", "activities").expect("activities");
    let activity_subjects: i64 = row
        .try_get("", "activity_subjects")
        .expect("activity subjects");
    assert_eq!(audits, 0);
    assert_eq!(activities, 0);
    assert_eq!(activity_subjects, 0);
}

#[tokio::test]
async fn activity_failure_rolls_back_the_audit_entry() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let sink = PgAuditSink::new(connection.clone());
    let server = ServerId::new();
    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor(), at(10)).with_server(server);
    let subject = domain_audit::AuditSubject::server(server, None);
    let bad_activity = ActivityDraft::new(AuditEvent::ServerPowerStart, None, at(10))
        .with_server(server)
        .with_subject(subject.clone())
        .with_subject(subject);

    let result = sink.append_with_activity(&draft, Some(&bad_activity)).await;
    assert!(
        result.is_err(),
        "duplicate activity subjects must fail the activity insert"
    );

    let row = connection
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT
                (SELECT count(*) FROM audit_entries)::bigint AS audits,
                (SELECT count(*) FROM activity_logs)::bigint AS activities"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    let audits: i64 = row.try_get("", "audits").expect("audits");
    let activities: i64 = row.try_get("", "activities").expect("activities");
    assert_eq!(audits, 0);
    assert_eq!(activities, 0);
}

#[tokio::test]
async fn transaction_scoped_audit_and_activity_commit_or_roll_back() {
    let connection = connect_locked().await;
    clear_audit(&connection).await;
    let sink = PgAuditSink::new(connection.clone());
    let unit_of_work = PgAuditUnitOfWork::new(connection.clone());
    let actor = actor();
    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(10));
    let activity = ActivityDraft::new(AuditEvent::ServerPowerStart, Some(actor.clone()), at(10));

    let mut transaction = unit_of_work.begin().await.expect("begin");
    sink.append_with_activity_in(transaction.as_mut(), &draft, Some(&activity))
        .await
        .expect("append in transaction");
    transaction.commit().await.expect("commit");

    let row = connection
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT
                (SELECT count(*) FROM audit_entries)::bigint AS audits,
                (SELECT count(*) FROM activity_logs)::bigint AS activities"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    let audits: i64 = row.try_get("", "audits").expect("audits");
    let activities: i64 = row.try_get("", "activities").expect("activities");
    assert_eq!(audits, 1);
    assert_eq!(activities, 1);

    let rolled_back = AuditDraft::new(AuditEvent::ServerUpdated, actor.clone(), at(20));
    let rolled_back_activity = ActivityDraft::new(AuditEvent::ServerPowerStop, Some(actor), at(20));
    let mut transaction = unit_of_work.begin().await.expect("begin");
    transaction
        .append(&rolled_back)
        .await
        .expect("append audit in transaction");
    transaction
        .append_activity(&rolled_back_activity)
        .await
        .expect("append activity in transaction");
    transaction.rollback().await.expect("rollback");

    let row = connection
        .query_one_raw(Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT
                (SELECT count(*) FROM audit_entries)::bigint AS audits,
                (SELECT count(*) FROM activity_logs)::bigint AS activities"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    let audits: i64 = row.try_get("", "audits").expect("audits");
    let activities: i64 = row.try_get("", "activities").expect("activities");
    assert_eq!(audits, 1);
    assert_eq!(activities, 1);
}
