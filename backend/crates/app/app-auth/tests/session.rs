//! `SessionService` use cases over the in-memory session repository.

use std::sync::Arc;

use app_auth::{SUPPORT_SESSION_NAME, SessionService, SessionStart};
use domain_audit::{
    Actor, AuditContext, AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery,
    AuditScope, AuthMethod, SubjectType,
};
use domain_sessions::SessionRepository as _;
use domain_sessions::fakes::InMemorySessionRepository;
use leaf_kernel::clock::FixedClock;
use leaf_kernel::id::UserId;
use leaf_kernel::policy::SessionPolicy;

struct Fixture {
    service: SessionService,
    audit: AuditContract,
}

fn fixture() -> Fixture {
    let at = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    let repository = Arc::new(InMemorySessionRepository::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let service = SessionService::new(
        repository,
        Arc::new(FixedClock::new(at)),
        SessionPolicy::default(),
        audit.sink.clone(),
    );
    Fixture { service, audit }
}

async fn entries(fixture: &Fixture, event: AuditEvent) -> Vec<AuditEntry> {
    let mut query = AuditQuery::new();
    query.event = Some(event);
    fixture
        .audit
        .repository
        .query(
            &query,
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query")
        .into_entries()
}

async fn start_session(
    fixture: &Fixture,
    user: UserId,
    name: &str,
) -> domain_sessions::DeviceSession {
    fixture
        .service
        .start(SessionStart {
            user_id: user,
            name: name.to_owned(),
            ip: Some("203.0.113.10".to_owned()),
            user_agent: Some("browser/1".to_owned()),
            remember_me: false,
        })
        .await
        .expect("starts")
}

#[tokio::test]
async fn support_sessions_expire_after_one_hour_and_record_the_client() {
    let at = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    let repository = Arc::new(InMemorySessionRepository::default());
    let service = SessionService::new(
        repository.clone(),
        Arc::new(FixedClock::new(at)),
        SessionPolicy::default(),
        domain_audit::fakes::in_memory_contract().sink,
    );
    let user = UserId::new();

    let session = service
        .start_support(
            user,
            Some("203.0.113.10".to_owned()),
            Some("support-agent".to_owned()),
        )
        .await
        .expect("starts");

    assert_eq!(session.user_id(), user);
    assert_eq!(session.name(), SUPPORT_SESSION_NAME);
    assert_eq!(session.ip(), Some("203.0.113.10"));
    assert_eq!(session.user_agent(), Some("support-agent"));
    assert!(!session.remember_me());
    assert_eq!(
        session.expires_at(),
        at + jiff::SignedDuration::from_hours(1)
    );
    assert_eq!(
        repository
            .find_by_id(session.id())
            .await
            .expect("lookup succeeds"),
        Some(session)
    );
}

#[tokio::test]
async fn starting_a_session_records_login_success_with_client_details() {
    let fixture = fixture();
    let user = UserId::new();

    let session = start_session(&fixture, user, "Laptop").await;

    let entries = entries(&fixture, AuditEvent::SecurityLoginSucceeded).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor().user_id(), Some(user));
    assert_eq!(entry.actor().auth_method(), Some(AuthMethod::Password));
    assert_eq!(entry.subjects()[0].kind(), SubjectType::User);
    assert_eq!(entry.subjects()[0].id(), user.to_string());
    assert_eq!(entry.ip(), Some("203.0.113.10"));
    assert_eq!(entry.user_agent(), Some("browser/1"));
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.properties()["device"], "Laptop");
    assert_eq!(entry.properties()["remember_me"], false);
    assert_eq!(session.name(), "Laptop");
}

#[tokio::test]
async fn revoking_a_session_records_actor_subject_and_outcome() {
    let fixture = fixture();
    let user = UserId::new();
    let session = start_session(&fixture, user, "Laptop").await;
    let context = AuditContext::from_actor(Actor::user(
        user,
        "user@example.com",
        None,
        AuthMethod::Session,
    ))
    .with_client(Some("203.0.113.4".to_owned()), Some("browser/1".to_owned()));

    fixture
        .service
        .revoke(context, session.id())
        .await
        .expect("revokes");

    let entries = entries(&fixture, AuditEvent::SecuritySessionRevoked).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor().user_id(), Some(user));
    assert_eq!(entry.actor().label(), "user@example.com");
    assert_eq!(entry.subjects()[0].kind(), SubjectType::User);
    assert_eq!(entry.subjects()[0].id(), user.to_string());
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.properties()["session_id"], session.id().to_string());
    assert_eq!(entry.properties()["name"], "Laptop");
}

#[tokio::test]
async fn logout_records_security_logout_for_the_ended_session() {
    let fixture = fixture();
    let user = UserId::new();
    let session = start_session(&fixture, user, "Laptop").await;

    fixture
        .service
        .revoke_any(user, session.id())
        .await
        .expect("logs out");
    fixture
        .service
        .revoke_any(user, session.id())
        .await
        .expect("unknown session is ignored");

    let entries = entries(&fixture, AuditEvent::SecurityLogout).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor().user_id(), Some(user));
    assert_eq!(entry.subjects()[0].kind(), SubjectType::User);
    assert_eq!(entry.subjects()[0].id(), user.to_string());
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.properties()["session_id"], session.id().to_string());
}

#[tokio::test]
async fn revoke_others_and_all_record_the_revoked_count() {
    let fixture = fixture();
    let user = UserId::new();
    let keep = start_session(&fixture, user, "Laptop").await;
    let _first = start_session(&fixture, user, "Phone").await;
    let _second = start_session(&fixture, user, "Tablet").await;

    let others = fixture
        .service
        .revoke_others(user, Some(keep.id()))
        .await
        .expect("revokes others");
    assert_eq!(others, 2);
    let all = fixture.service.revoke_all(user).await.expect("revokes all");
    assert_eq!(all, 1);

    let entries = entries(&fixture, AuditEvent::SecuritySessionRevoked).await;
    assert_eq!(entries.len(), 2);
    let others_entry = entries
        .iter()
        .find(|entry| entry.properties()["scope"] == "others")
        .expect("others entry");
    assert_eq!(others_entry.properties()["count"], 2);
    assert_eq!(others_entry.properties()["keep"], keep.id().to_string());
    assert_eq!(others_entry.actor().user_id(), Some(user));
    assert_eq!(others_entry.subjects()[0].id(), user.to_string());

    let all_entry = entries
        .iter()
        .find(|entry| entry.properties()["scope"] == "all")
        .expect("all entry");
    assert_eq!(all_entry.properties()["count"], 1);
    assert_eq!(all_entry.actor().user_id(), Some(user));
    assert_eq!(all_entry.outcome(), AuditOutcome::Success);
}
