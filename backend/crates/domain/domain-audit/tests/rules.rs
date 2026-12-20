use domain_audit::{
    ActivityDraft, Actor, AuditCategory, AuditDraft, AuditEntry, AuditEvent, AuditOutcome,
    AuditSource, AuditSubject, FieldChange, SubjectType, compute_hash, redact_properties,
    verify_entries,
};
use jiff::Timestamp;
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};
use serde_json::json;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).expect("valid timestamp")
}

fn user() -> Actor {
    Actor::user(
        UserId::new(),
        "owner@example.test",
        Some("owner"),
        domain_audit::AuthMethod::Session,
    )
}

#[test]
fn every_event_round_trips_with_its_category() {
    assert_ne!(AuditEvent::ALL.len(), 0);

    for &event in AuditEvent::ALL {
        let wire = event.as_str();
        assert_eq!(
            wire.parse::<AuditEvent>().expect("event parses"),
            event,
            "wire {wire}"
        );

        let category = event.category();
        assert_eq!(
            category
                .as_str()
                .parse::<AuditCategory>()
                .expect("category parses"),
            category
        );
        assert!(
            wire.starts_with(&format!("{}.", category.as_str()))
                || (category == AuditCategory::Server && wire.starts_with("server:")),
            "{wire} does not match category {}",
            category.as_str()
        );
    }

    assert!("not.an.event".parse::<AuditEvent>().is_err());
    assert!("not-a-category".parse::<AuditCategory>().is_err());
}

#[test]
fn categories_round_trip() {
    for category in AuditCategory::ALL {
        assert_eq!(
            category
                .as_str()
                .parse::<AuditCategory>()
                .expect("category parses"),
            category
        );
    }
}

#[test]
fn secret_values_are_redacted_from_properties() {
    assert!(domain_audit::is_secret_key("password"));
    assert!(domain_audit::is_secret_key("db_password"));
    assert!(domain_audit::is_secret_key("access_token"));
    assert!(domain_audit::is_secret_key("password_hash"));
    assert!(domain_audit::is_secret_key("Authorization"));
    assert!(domain_audit::is_secret_key("credentials"));
    assert!(domain_audit::is_secret_key("api_key"));
    assert!(!domain_audit::is_secret_key("hostname"));

    let redacted = redact_properties(
        &json!({
            "hostname": "node-1",
            "password": "hunter2",
            "nested": { "token": "abc", "memory_mb": 4096 },
            "headers": { "X-Api-Key": "secret" },
            "credentials": ["a", "b"]
        }),
        domain_audit::DEFAULT_MAX_PROPERTY_BYTES,
    );

    assert_eq!(redacted["hostname"], "node-1");
    assert_eq!(redacted["password"], "[redacted]");
    assert_eq!(redacted["nested"]["token"], "[redacted]");
    assert_eq!(redacted["nested"]["memory_mb"], 4096);
    assert_eq!(redacted["headers"], "[redacted]");
    assert_eq!(redacted["credentials"], "[redacted]");
}

#[test]
fn oversized_properties_are_bounded() {
    let huge = "x".repeat(10_000);
    let redacted = redact_properties(
        &json!({ "notes": huge }),
        domain_audit::DEFAULT_MAX_PROPERTY_BYTES,
    );
    let encoded = serde_json::to_string(&redacted).expect("serializable");
    assert!(
        encoded.len() <= domain_audit::DEFAULT_MAX_PROPERTY_BYTES,
        "encoded size {} exceeds bound",
        encoded.len()
    );
    assert!(encoded.contains("truncated"));
}

#[test]
fn changed_field_records_previous_and_current() {
    let change = FieldChange::diff("memory_mb", Some(json!(1024)), Some(json!(2048)))
        .expect("changed field");
    assert_eq!(change.field(), "memory_mb");
    assert_eq!(change.previous(), Some(&json!(1024)));
    assert_eq!(change.current(), Some(&json!(2048)));
    assert!(!change.is_redacted());
}

#[test]
fn unchanged_save_produces_no_change() {
    assert!(FieldChange::diff("memory_mb", Some(json!(1024)), Some(json!(1024))).is_none());
    assert!(FieldChange::diff("notes", None, None).is_none());

    let draft = AuditDraft::new(AuditEvent::ServerUpdated, user(), at(1))
        .with_server(ServerId::new())
        .with_changes(Vec::new());
    assert_eq!(draft.changes(), []);
}

#[test]
fn secret_field_change_omits_values() {
    let change = FieldChange::diff(
        "password",
        Some(json!("old-secret")),
        Some(json!("new-secret")),
    )
    .expect("changed secret");
    assert!(change.is_redacted());
    assert_eq!(change.previous(), None);
    assert_eq!(change.current(), None);
    assert!(FieldChange::diff("password", Some(json!("same")), Some(json!("same"))).is_none());
}

#[test]
fn hash_is_independent_of_json_key_order() {
    let actor = user();
    let occurred = at(1);
    let recorded = at(2);

    let first = AuditDraft::new(AuditEvent::ServerUpdated, actor.clone(), occurred)
        .with_properties(json!({ "a": 1, "b": { "c": 2, "d": 3 } }));
    let second = AuditDraft::new(AuditEvent::ServerUpdated, actor, occurred)
        .with_id(first.id())
        .with_event_id(first.event_id())
        .with_correlation(first.correlation_id())
        .with_properties(json!({ "b": { "d": 3, "c": 2 }, "a": 1 }));

    assert_eq!(
        compute_hash(None, &first, recorded),
        compute_hash(None, &second, recorded)
    );
}

#[test]
fn chain_verification_reports_first_broken_entry() {
    let actor = user();
    let first = AuditEntry::new(
        AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(1)),
        1,
        at(1),
        None,
    );
    let second = AuditEntry::new(
        AuditDraft::new(AuditEvent::ServerUpdated, actor.clone(), at(2)),
        2,
        at(2),
        Some(first.hash().to_vec()),
    );
    let third = AuditEntry::new(
        AuditDraft::new(AuditEvent::ServerDeleted, actor, at(3)),
        3,
        at(3),
        Some(second.hash().to_vec()),
    );

    let report = verify_entries(&[first.clone(), second.clone(), third]);
    assert!(report.is_valid());
    assert_eq!(report.checked(), 3);
    assert_eq!(report.first_broken_sequence(), None);
    assert_eq!(report.head_sequence(), Some(3));

    let broken = AuditEntry::new(
        AuditDraft::new(AuditEvent::ServerUpdated, user(), at(4)),
        4,
        at(4),
        Some(vec![0; 32]),
    );
    let report = verify_entries(&[first, second, broken]);
    assert!(!report.is_valid());
    assert_eq!(report.first_broken_sequence(), Some(4));
}

#[test]
fn actor_context_captures_token_and_authentication() {
    let token_id = leaf_kernel::id::ApiKeyId::new();
    let actor = Actor::user_with_token(
        UserId::new(),
        "admin@example.test",
        Some("root admin"),
        token_id,
    );
    assert_eq!(
        actor.user_id().expect("user id"),
        actor.user_id().expect("user id")
    );
    assert_eq!(actor.token_id(), Some(token_id));
    assert_eq!(actor.auth_method(), Some(domain_audit::AuthMethod::ApiKey));
    assert_eq!(actor.label(), "admin@example.test");
    assert_eq!(actor.role(), Some("root admin"));

    let system = Actor::system("worker", Some("cpu-auto-suspend"));
    assert_eq!(system.kind(), "system");
    assert_eq!(system.user_id(), None);
    assert_eq!(system.role(), Some("cpu-auto-suspend"));
}

#[test]
fn draft_captures_organization_subjects_and_client_details() {
    let organization = OrganizationId::new();
    let server = ServerId::new();
    let node = NodeId::new();
    let draft = AuditDraft::new(AuditEvent::ServerStatusChanged, user(), at(10))
        .with_outcome(AuditOutcome::Success)
        .with_organization(organization)
        .with_server(server)
        .with_node(node)
        .with_subject(AuditSubject::server(server, Some("web-1".to_owned())))
        .with_subject(AuditSubject::organization(organization, None))
        .with_source(AuditSource::Panel)
        .with_client(Some("203.0.113.7".to_owned()), Some("browser".to_owned()))
        .with_properties(json!({ "status": "running" }));

    assert_eq!(draft.organization_id(), Some(organization));
    assert_eq!(draft.server_id(), Some(server));
    assert_eq!(draft.node_id(), Some(node));
    assert_eq!(draft.subjects().len(), 2);
    assert_eq!(draft.subjects()[0].kind(), SubjectType::Server);
    assert_eq!(draft.ip(), Some("203.0.113.7"));
    assert_eq!(draft.user_agent(), Some("browser"));
    assert_eq!(draft.outcome(), AuditOutcome::Success);
}

#[test]
fn webhook_catalog_covers_every_event_and_rejects_unknown_events() {
    let global = domain_audit::EventScope::Global.catalog();
    assert_eq!(global.len(), AuditEvent::ALL.len());
    for &event in AuditEvent::ALL {
        assert!(global.contains(&event));
        let parsed = domain_audit::parse_webhook_events(
            domain_audit::EventScope::Global,
            &[event.as_str().to_owned()],
        )
        .expect("global subscription accepts every event");
        assert_eq!(parsed, vec![event]);
        assert_ne!(event.label(), "");
    }

    let server = domain_audit::EventScope::Server.catalog();
    for &event in AuditEvent::ALL {
        let allowed = domain_audit::EventScope::Server.allows(event);
        assert_eq!(server.contains(&event), allowed);
        if allowed {
            assert_eq!(
                domain_audit::parse_webhook_events(
                    domain_audit::EventScope::Server,
                    &[event.as_str().to_owned()],
                )
                .expect("server subscription accepts server events"),
                vec![event]
            );
        } else {
            assert!(
                domain_audit::parse_webhook_events(
                    domain_audit::EventScope::Server,
                    &[event.as_str().to_owned()],
                )
                .is_err()
            );
        }
    }

    assert!(
        domain_audit::parse_webhook_events(
            domain_audit::EventScope::Global,
            &["not.a.real.event".to_owned()],
        )
        .is_err()
    );
    assert!(domain_audit::parse_webhook_events(domain_audit::EventScope::Global, &[]).is_err());
}

#[test]
fn activity_drafts_convert_to_audit_drafts() {
    let server = ServerId::new();
    let node = NodeId::new();
    let draft = ActivityDraft::new(AuditEvent::ServerFileWrite, None, at(10))
        .with_server(server)
        .with_node(node)
        .with_description(Some("wrote a file".to_owned()))
        .with_properties(json!({ "path": "/tmp/a", "password": "secret" }))
        .with_outcome(AuditOutcome::Failure);
    let audit = draft.to_audit_draft();

    assert_eq!(audit.event(), AuditEvent::ServerFileWrite);
    assert_eq!(audit.outcome(), AuditOutcome::Failure);
    assert_eq!(audit.server_id(), Some(server));
    assert_eq!(audit.node_id(), Some(node));
    assert_eq!(audit.actor().label(), "panel");
    assert_eq!(audit.properties()["description"], json!("wrote a file"));
    assert_eq!(audit.properties()["password"], json!("[redacted]"));
}

#[test]
fn task_events_use_the_task_category() {
    for event in [
        AuditEvent::TaskQueued,
        AuditEvent::TaskStarted,
        AuditEvent::TaskSucceeded,
        AuditEvent::TaskFailed,
        AuditEvent::TaskCancelled,
    ] {
        assert_eq!(event.category(), AuditCategory::Task);
    }
}
