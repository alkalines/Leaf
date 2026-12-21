use std::sync::Arc;

use app_audit::ActivityIngestionService;
use domain_audit::{
    ActivityQuery, ActivityScope, AuditDraft, AuditEvent, AuditOutcome, AuditQuery as LedgerQuery,
    AuditRepository, AuditScope, DaemonActivityRecord, SubjectType,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use leaf_kernel::clock::Clock as _;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde_json::json;

struct Harness {
    service: ActivityIngestionService,
    repository: Arc<dyn AuditRepository>,
    sink: Arc<dyn domain_audit::AuditSink>,
    servers: Arc<InMemoryServerRepository>,
    clock: Arc<FixedClock>,
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

fn harness() -> Harness {
    let contract = domain_audit::fakes::in_memory_contract();
    let servers = Arc::new(InMemoryServerRepository::default());
    let clock = Arc::new(FixedClock::new(at(1000)));
    let service =
        ActivityIngestionService::new(contract.sink.clone(), servers.clone(), clock.clone());
    Harness {
        service,
        repository: contract.repository,
        sink: contract.sink,
        servers,
        clock,
    }
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("valid spec")
}

async fn store_server(harness: &Harness, node_id: NodeId, owner: ServerOwner) -> ServerId {
    let server = Server::new(
        ServerId::new(),
        owner,
        node_id,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("valid server");
    let id = server.id();
    harness.servers.create(&server).await.expect("stored");
    id
}

fn record(server: ServerId, user: UserId, event: &str) -> DaemonActivityRecord {
    DaemonActivityRecord {
        user: Some(user.to_string()),
        server: Some(server.to_string()),
        event: event.to_owned(),
        metadata: json!({ "path": "/srv/a.txt" }),
        ip: Some("203.0.113.7".to_owned()),
        timestamp: Some("2026-12-15T10:00:00Z".to_owned()),
    }
}

#[tokio::test]
async fn daemon_event_is_stored_with_agent_source_and_server_subject() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;

    let stored = harness
        .service
        .ingest_event(node, "event-1", &record(server, user, "server:file.write"))
        .await
        .expect("ingest")
        .expect("stored");
    assert_eq!(stored.event(), AuditEvent::ServerFileWrite);
    assert_eq!(stored.source().as_str(), "agent");
    assert_eq!(stored.server_id(), Some(server));
    assert_eq!(
        stored.actor().and_then(domain_audit::Actor::user_id),
        Some(user)
    );
    assert_eq!(stored.ip(), Some("203.0.113.7"));
    assert_eq!(stored.subjects()[0].kind(), SubjectType::Server);
    assert_eq!(stored.properties()["path"], "/srv/a.txt");

    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(page.entries(), std::slice::from_ref(&stored));

    let audit = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(audit.entries().len(), 1);
    assert_eq!(audit.entries()[0].event(), AuditEvent::ServerFileWrite);
    assert_eq!(audit.entries()[0].source().as_str(), "agent");
}

#[tokio::test]
async fn foreign_server_and_non_server_events_are_ignored() {
    let harness = harness();
    let reporting_node = NodeId::new();
    let other_node = NodeId::new();
    let user = UserId::new();
    let foreign_server = store_server(&harness, other_node, ServerOwner::User(user)).await;

    let foreign = harness
        .service
        .ingest_event(
            reporting_node,
            "event-foreign",
            &record(foreign_server, user, "server:file.write"),
        )
        .await
        .expect("ingest");
    assert!(foreign.is_none());

    let non_server = harness
        .service
        .ingest_event(
            reporting_node,
            "event-user",
            &DaemonActivityRecord {
                event: "user:login".to_owned(),
                server: Some(foreign_server.to_string()),
                ..record(foreign_server, user, "user:login")
            },
        )
        .await
        .expect("ingest");
    assert!(non_server.is_none());

    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(page.entries(), []);
}

#[tokio::test]
async fn unparseable_timestamp_uses_clock_and_preserves_reported_value() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;
    let mut bad = record(server, user, "server:file.write");
    bad.timestamp = Some("yesterday-ish".to_owned());
    bad.ip = None;

    let stored = harness
        .service
        .ingest_event(node, "event-bad-time", &bad)
        .await
        .expect("ingest")
        .expect("stored");
    assert_eq!(stored.occurred_at(), harness.clock.now());
    assert_eq!(stored.properties()["reported_timestamp"], "yesterday-ish");
    assert_eq!(stored.ip(), Some("127.0.0.1"));
}

#[tokio::test]
async fn a_missing_actor_is_recorded_as_the_node_agent() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;
    let mut anonymous = record(server, user, "server:file.write");
    anonymous.user = None;

    let stored = harness
        .service
        .ingest_event(node, "event-no-actor", &anonymous)
        .await
        .expect("ingest")
        .expect("stored");
    let actor = stored.actor().expect("a default actor");
    assert_eq!(actor.kind(), "system");
    assert_eq!(actor.user_id(), None);
}

#[tokio::test]
async fn a_duplicate_event_id_is_stored_once() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;
    let record = record(server, user, "server:file.write");

    let first = harness
        .service
        .ingest_event(node, "event-dup", &record)
        .await
        .expect("first")
        .expect("stored");
    let second = harness
        .service
        .ingest_event(node, "event-dup", &record)
        .await
        .expect("second")
        .expect("existing");

    assert_eq!(first.id(), second.id());
    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(page.entries().len(), 1);
    let audit = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(audit.entries().len(), 1);
}

#[tokio::test]
async fn the_same_event_id_from_another_node_is_a_distinct_entry() {
    let harness = harness();
    let first_node = NodeId::new();
    let second_node = NodeId::new();
    let user = UserId::new();
    let first_server = store_server(&harness, first_node, ServerOwner::User(user)).await;
    let second_server = store_server(&harness, second_node, ServerOwner::User(user)).await;

    harness
        .service
        .ingest_event(
            first_node,
            "event-shared",
            &record(first_server, user, "server:file.write"),
        )
        .await
        .expect("first")
        .expect("stored");
    harness
        .service
        .ingest_event(
            second_node,
            "event-shared",
            &record(second_server, user, "server:file.write"),
        )
        .await
        .expect("second")
        .expect("stored");

    let audit = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(audit.entries().len(), 2);
}

#[tokio::test]
async fn security_event_is_stored_in_audit_and_admin_entries_stay_out_of_feeds() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;

    let stored = harness
        .service
        .ingest_event(node, "event-crash", &record(server, user, "server:crashed"))
        .await
        .expect("ingest")
        .expect("stored");

    let audit = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(audit.entries().len(), 1);
    assert_eq!(audit.entries()[0].event(), AuditEvent::ServerCrashed);
    assert_eq!(audit.entries()[0].actor().kind(), "user");
    assert_eq!(
        audit.entries()[0].source(),
        domain_audit::AuditSource::Agent
    );
    assert_eq!(audit.entries()[0].subjects()[0].kind(), SubjectType::Server);

    let admin = AuditDraft::new(
        AuditEvent::AdminSettingsUpdated,
        domain_audit::Actor::user(
            user,
            "admin@example.test",
            Some("admin"),
            domain_audit::AuthMethod::Session,
        ),
        at(30),
    )
    .with_outcome(AuditOutcome::Success)
    .with_subject(domain_audit::AuditSubject::user(user, None));
    harness.sink.append(&admin).await.expect("admin audit");

    let server_scope = ActivityScope::Server {
        server_id: server,
        see_ip: true,
    };
    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &server_scope)
        .await
        .expect("server feed");
    assert_eq!(page.entries().len(), 1);
    assert_eq!(page.entries()[0].event(), AuditEvent::ServerCrashed);

    let account_scope = ActivityScope::Account {
        user_id: user,
        see_ip: true,
    };
    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &account_scope)
        .await
        .expect("account feed");
    assert_eq!(page.entries().len(), 1);
    assert_eq!(page.entries()[0].event(), AuditEvent::ServerCrashed);

    let ledger = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(ledger.entries().len(), 2);
    assert_eq!(stored.event(), AuditEvent::ServerCrashed);
}

#[tokio::test]
async fn activity_retention_leaves_audit_entries() {
    let harness = harness();
    let node = NodeId::new();
    let user = UserId::new();
    let server = store_server(&harness, node, ServerOwner::User(user)).await;
    harness
        .service
        .ingest_event(node, "event-crash", &record(server, user, "server:crashed"))
        .await
        .expect("ingest");

    let pruned = harness
        .repository
        .prune_activity(at(2_000_000_000))
        .await
        .expect("prune");
    assert_eq!(pruned, 0);
    let page = harness
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("activity after prune");
    assert_eq!(page.entries().len(), 1);

    let audit = harness
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit after prune");
    assert_eq!(audit.entries().len(), 1);
    assert!(
        harness
            .repository
            .verify_integrity()
            .await
            .expect("integrity")
            .is_valid()
    );
}
