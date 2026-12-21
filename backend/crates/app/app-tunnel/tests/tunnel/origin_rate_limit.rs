//! Origin allowlist and open rate-limit tests.

use crate::common::{
    Fixture, PANEL_ORIGIN, origin, owner_actor, public_key, request, server_on, subuser_actor,
};
use app_tunnel::{
    OpenRateLimit, Origin, TunnelAction, TunnelConfig, TunnelKind, TunnelOpenRequest,
};
use domain_access::ServerPermission;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

fn config_with_limit(max_opens: u32, window_seconds: i64) -> TunnelConfig {
    TunnelConfig::new(
        [PANEL_ORIGIN.to_owned()],
        60,
        3600,
        600,
        OpenRateLimit::new(max_opens, window_seconds).expect("a valid rate limit"),
    )
    .expect("a valid tunnel config")
}

#[tokio::test]
async fn an_allowed_origin_opens_a_session() {
    let fixture = Fixture::new();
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
        .expect("the panel origin is allowed");

    assert_eq!(fixture.transport.open_count(), 1);
    assert_eq!(
        fixture
            .manager
            .session(handle.id())
            .expect("active")
            .state(),
        app_tunnel::TunnelSessionState::Open
    );
}

#[tokio::test]
async fn a_mismatched_origin_is_refused_before_opening_the_node_stream() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let evil = Origin::new("https://evil.example.com").expect("a valid origin");

    let error = fixture
        .manager
        .open(
            request(
                owner_actor(owner, node),
                &server,
                TunnelKind::Console,
                TunnelAction::Open,
            )
            .with_origin(Some(evil)),
        )
        .await
        .expect_err("a foreign origin is refused");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.transport.open_count(), 0);
    assert_eq!(fixture.signer.sign_count(), 0);
}

#[tokio::test]
async fn a_missing_origin_is_refused_when_required() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    let error = fixture
        .manager
        .open(
            request(
                owner_actor(owner, node),
                &server,
                TunnelKind::Console,
                TunnelAction::Open,
            )
            .with_origin(None),
        )
        .await
        .expect_err("browsers must send an origin");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.transport.open_count(), 0);
}

#[tokio::test]
async fn a_missing_origin_is_allowed_when_the_policy_permits_it() {
    let config = crate::common::default_config().with_origin_required(false);
    let fixture = Fixture::with_config(config);
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    let handle = fixture
        .manager
        .open(
            TunnelOpenRequest::new(
                owner_actor(owner, node),
                server.clone(),
                TunnelKind::Console,
                TunnelAction::Open,
                public_key(),
            )
            .with_origin(None),
        )
        .await
        .expect("the optional origin policy accepts a missing origin");

    assert_eq!(
        fixture.manager.session(handle.id()).expect("active").kind(),
        TunnelKind::Console
    );
    assert_eq!(fixture.transport.open_count(), 1);
}

#[tokio::test]
async fn open_rate_limit_refuses_a_burst_then_recovers_after_the_window() {
    let fixture = Fixture::with_config(config_with_limit(2, 60));
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    for _ in 0..2 {
        fixture
            .open(
                owner_actor(owner, node),
                &server,
                TunnelKind::Console,
                TunnelAction::Open,
            )
            .await
            .expect("within the burst allowance");
    }

    let error = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect_err("the third open exceeds the window");

    assert_eq!(error, DomainError::rate_limited(60));
    assert_eq!(fixture.transport.open_count(), 2);
    assert_eq!(fixture.signer.sign_count(), 2);

    fixture.advance(60);
    fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the window rolled over");

    assert_eq!(fixture.transport.open_count(), 3);
}

#[tokio::test]
async fn open_rate_limit_applies_per_user_and_per_server() {
    let fixture = Fixture::with_config(config_with_limit(1, 60));
    let user_a = UserId::new();
    let user_b = UserId::new();
    let node = NodeId::new();
    let server_one = server_on(node, user_a, "leaf-one");
    let server_two = server_on(node, user_a, "leaf-two");
    let server_three = server_on(node, user_b, "leaf-three");

    fixture
        .open(
            owner_actor(user_a, node),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the first open is allowed");

    let per_user = fixture
        .open(
            owner_actor(user_a, node),
            &server_two,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect_err("the user exhausted their allowance");
    assert!(matches!(per_user, DomainError::RateLimited { .. }));

    let per_server = fixture
        .open(
            owner_actor(user_b, node),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect_err("the server exhausted its allowance");
    assert!(matches!(per_server, DomainError::RateLimited { .. }));

    fixture
        .open(
            owner_actor(user_b, node),
            &server_three,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("an unused user and server are allowed");

    assert_eq!(fixture.transport.open_count(), 2);

    fixture.advance(60);
    fixture
        .open(
            owner_actor(user_b, node),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("both windows rolled over");
}

#[tokio::test]
async fn unauthorized_attempts_do_not_consume_the_allowance() {
    let fixture = Fixture::with_config(config_with_limit(1, 60));
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let reader = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    for _ in 0..3 {
        let error = fixture
            .open(
                reader.clone(),
                &server,
                TunnelKind::Console,
                TunnelAction::Open,
            )
            .await
            .expect_err("the subuser lacks console access");
        assert_eq!(error, DomainError::Forbidden);
    }

    fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("refused attempts must not exhaust the owner allowance");
    assert_eq!(fixture.transport.open_count(), 1);
}

#[test]
fn an_origin_must_be_non_blank() {
    assert!(Origin::new("   ").is_err());
    assert_eq!(origin().as_str(), PANEL_ORIGIN);
}
