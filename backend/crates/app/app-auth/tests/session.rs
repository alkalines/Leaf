//! `SessionService` use cases over the in-memory session repository.

use std::sync::Arc;

use app_auth::{SUPPORT_SESSION_NAME, SessionService};
use domain_sessions::SessionRepository as _;
use domain_sessions::fakes::InMemorySessionRepository;
use leaf_kernel::clock::FixedClock;
use leaf_kernel::id::UserId;
use leaf_kernel::policy::SessionPolicy;

#[tokio::test]
async fn support_sessions_expire_after_one_hour_and_record_the_client() {
    let at = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    let repository = Arc::new(InMemorySessionRepository::default());
    let service = SessionService::new(
        repository.clone(),
        Arc::new(FixedClock::new(at)),
        SessionPolicy::default(),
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
