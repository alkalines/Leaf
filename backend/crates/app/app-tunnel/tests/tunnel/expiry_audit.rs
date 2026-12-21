//! Audit record and session expiry cleanup tests.

use crate::common::{Fixture, PANEL_ORIGIN, owner_actor, server_on};
use app_tunnel::{
    OpenRateLimit, TunnelAction, TunnelCloseReason, TunnelConfig, TunnelFrame, TunnelKind,
};
use leaf_kernel::id::{NodeId, UserId};

fn config(absolute_timeout_seconds: i64, idle_timeout_seconds: i64) -> TunnelConfig {
    TunnelConfig::new(
        [PANEL_ORIGIN.to_owned()],
        60,
        absolute_timeout_seconds,
        idle_timeout_seconds,
        OpenRateLimit::new(100, 60).expect("a valid rate limit"),
    )
    .expect("a valid tunnel config")
}

#[tokio::test]
async fn audit_records_capture_the_full_session_lifecycle() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let opened_at = fixture.now();
    let handle = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Backup,
            TunnelAction::Create,
        )
        .await
        .expect("the owner opens a backup stream");
    let session = handle.session().clone();

    fixture.advance(5);
    fixture
        .manager
        .close(session.id())
        .await
        .expect("the session closes");

    let records = fixture.manager.audit_records();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record.session_id(), session.id());
    assert_eq!(record.user_id(), owner);
    assert_eq!(record.server_id(), server.id());
    assert_eq!(record.node_id(), node);
    assert_eq!(record.kind(), TunnelKind::Backup);
    assert_eq!(record.capability_id(), session.capability_id());
    assert_eq!(record.opened_at(), opened_at);
    assert_eq!(record.closed_at().as_second(), opened_at.as_second() + 5);
    assert_eq!(record.reason(), TunnelCloseReason::ClosedByClient);
}

#[tokio::test]
async fn absolute_lifetime_expiry_closes_the_session() {
    let fixture = Fixture::with_config(config(10, 100));
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let handle = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a console");
    let session_id = handle.id();

    fixture.advance(9);
    assert_eq!(
        fixture
            .manager
            .cleanup_expired()
            .await
            .expect("cleanup runs"),
        Vec::new()
    );
    assert_eq!(fixture.manager.active_sessions().len(), 1);

    fixture.advance(1);
    let closed = fixture
        .manager
        .cleanup_expired()
        .await
        .expect("cleanup runs");

    assert_eq!(closed, vec![session_id]);
    assert!(fixture.transport.stream(0).is_closed());
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
    let records = fixture.manager.audit_records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].reason(), TunnelCloseReason::Expired);
    assert_eq!(
        records[0].closed_at().as_second(),
        records[0].opened_at().as_second() + 10
    );
}

#[tokio::test]
async fn idle_timeout_closes_inactive_sessions_but_activity_keeps_them_open() {
    let fixture = Fixture::with_config(config(1000, 5));
    let owner = UserId::new();
    let node = NodeId::new();
    let first_server = server_on(node, owner, "leaf-one");
    let second_server = server_on(node, owner, "leaf-two");

    let inactive = fixture
        .open(
            owner_actor(owner, node),
            &first_server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the first console opens");
    let active = fixture
        .open(
            owner_actor(owner, node),
            &second_server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the second console opens");

    fixture.advance(4);
    fixture
        .manager
        .send_frame(
            active.id(),
            TunnelFrame::new(1, b"keepalive".to_vec(), false),
        )
        .await
        .expect("activity resets the idle timer");

    fixture.advance(2);
    let closed = fixture
        .manager
        .cleanup_expired()
        .await
        .expect("cleanup runs");
    assert_eq!(closed, vec![inactive.id()]);
    assert!(fixture.transport.stream(0).is_closed());
    assert!(!fixture.transport.stream(1).is_closed());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![active.session().clone()]
    );
    let records = fixture.manager.audit_records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].reason(), TunnelCloseReason::IdleTimeout);

    fixture.advance(4);
    let closed = fixture
        .manager
        .cleanup_expired()
        .await
        .expect("cleanup runs again");
    assert_eq!(closed, vec![active.id()]);
    assert!(fixture.transport.stream(1).is_closed());
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
}
