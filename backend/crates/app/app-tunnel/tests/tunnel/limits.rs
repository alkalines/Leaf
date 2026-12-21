//! Limits, backpressure, slow-consumer cancellation, and audit-record tests.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use app_tunnel::{
    SessionRevocationNotifier, TunnelAction, TunnelCapabilityRequest, TunnelCloseReason,
    TunnelConfig, TunnelFrame, TunnelKind, TunnelSessionManager, TunnelTransport,
};
use async_trait::async_trait;
use domain_nodes::NodeGrantSigner;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{NodeId, UserId};

use crate::common::{
    FakeTransport, Fixture, RecordingSigner, default_config, origin, owner_actor, server_on,
};

fn limited_config() -> TunnelConfig {
    default_config()
        .with_max_frame_bytes(16)
        .expect("valid frame limit")
        .with_max_stream_bytes(24)
        .expect("valid byte limit")
        .with_max_buffered_frames(1)
        .expect("valid buffer")
        .with_slow_consumer_timeout_seconds(1)
        .expect("valid timeout")
}

#[tokio::test]
async fn oversized_outgoing_frame_is_refused_and_session_stays_open() {
    let fixture = Fixture::with_config(limited_config());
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
        .expect("the console opens");

    let error = fixture
        .manager
        .send_frame(handle.id(), TunnelFrame::new(0, vec![b'x'; 17], false))
        .await
        .expect_err("an oversized frame is refused");

    assert!(
        matches!(error, DomainError::Validation { field: "frame", .. }),
        "{error}"
    );
    assert_eq!(fixture.transport.stream(0).sent(), Vec::new());
    assert_eq!(fixture.manager.active_sessions().len(), 1);
}

#[tokio::test]
async fn stream_byte_cap_closes_the_session_and_records_the_reason() {
    let fixture = Fixture::with_config(limited_config());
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
        .expect("the console opens");

    fixture
        .manager
        .send_frame(handle.id(), TunnelFrame::new(0, vec![b'a'; 10], false))
        .await
        .expect("within the cap");
    let error = fixture
        .manager
        .send_frame(handle.id(), TunnelFrame::new(1, vec![b'b'; 15], false))
        .await
        .expect_err("the byte cap refuses the second frame");

    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "stream",
                ..
            }
        ),
        "{error}"
    );
    assert!(fixture.transport.stream(0).is_closed());
    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].reason(), TunnelCloseReason::LimitExceeded);
    assert_eq!(audit[0].bytes_out(), 10);
}

#[tokio::test(start_paused = true)]
async fn slow_consumer_is_cancelled_after_the_bounded_buffer_and_timeout() {
    let fixture = Fixture::with_config(limited_config());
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
        .expect("the console opens");

    for sequence in 0..3 {
        fixture.transport.stream(0).push_incoming(TunnelFrame::new(
            sequence,
            b"output".to_vec(),
            false,
        ));
    }
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert!(fixture.manager.session(handle.id()).is_none());
    assert!(fixture.transport.stream(0).is_closed());
    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].reason(), TunnelCloseReason::SlowConsumer);
    assert_eq!(audit[0].session_id(), handle.id());
    assert_eq!(audit[0].capability_id(), handle.session().capability_id());
    assert!(audit[0].bytes_in() >= 6);
}

#[tokio::test]
async fn backpressure_keeps_every_frame_without_dropping() {
    let fixture = Fixture::with_config(limited_config());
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
        .expect("the console opens");

    for sequence in 0..3 {
        fixture
            .transport
            .stream(0)
            .push_incoming(TunnelFrame::new(sequence, vec![b'x'; 4], false));
    }

    for sequence in 0..3 {
        let frame = tokio::time::timeout(Duration::from_secs(1), fixture.manager.recv(handle.id()))
            .await
            .expect("a frame arrives")
            .expect("the session is open")
            .expect("a frame");
        assert_eq!(frame.sequence(), sequence);
        assert_eq_bytes(&frame, 4);
    }
    assert!(fixture.manager.session(handle.id()).is_some());
}

fn assert_eq_bytes(frame: &TunnelFrame, expected: usize) {
    assert_eq!(frame.data().len(), expected);
}

#[tokio::test]
async fn oversized_incoming_frame_closes_with_limit_exceeded() {
    let fixture = Fixture::with_config(limited_config());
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
        .expect("the console opens");

    fixture
        .transport
        .stream(0)
        .push_incoming(TunnelFrame::new(0, vec![b'x'; 17], false));
    let error = fixture
        .manager
        .recv(handle.id())
        .await
        .expect_err("the oversized frame is refused");
    assert!(
        matches!(error, DomainError::Validation { field: "frame", .. }),
        "{error}"
    );
    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].reason(), TunnelCloseReason::LimitExceeded);
    assert!(fixture.transport.stream(0).is_closed());
}

#[tokio::test]
async fn audit_records_include_session_capability_bytes_and_reason() {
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
        .expect("the console opens");
    let session = handle.session().clone();

    fixture
        .manager
        .send_frame(handle.id(), TunnelFrame::new(0, b"hello".to_vec(), false))
        .await
        .expect("sends input");
    fixture
        .transport
        .stream(0)
        .push_incoming(TunnelFrame::new(0, b"four".to_vec(), false));
    fixture
        .manager
        .recv(handle.id())
        .await
        .expect("receives output")
        .expect("a frame");
    fixture.manager.close(handle.id()).await.expect("closes");

    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    let record = &audit[0];
    assert_eq!(record.session_id(), session.id());
    assert_eq!(record.capability_id(), session.capability_id());
    assert_eq!(record.bytes_out(), 5);
    assert_eq!(record.bytes_in(), 4);
    assert_eq!(record.bytes(), 9);
    assert_eq!(record.reason(), TunnelCloseReason::ClosedByClient);
}

#[derive(Default)]
struct RecordingRevoker {
    revoked: Mutex<Vec<(NodeId, String, TunnelKind, String)>>,
}

#[async_trait]
impl SessionRevocationNotifier for RecordingRevoker {
    async fn revoked(
        &self,
        node_id: NodeId,
        capability_id: &str,
        _instance: &GrantInstance,
        kind: TunnelKind,
        reason: &str,
    ) -> Result<(), DomainError> {
        self.revoked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((node_id, capability_id.to_owned(), kind, reason.to_owned()));
        Ok(())
    }
}

#[tokio::test]
async fn direct_vnc_capability_is_validated_and_revoked_with_a_node_notification() {
    let at = "2026-12-21T10:00:00Z".parse().expect("a valid timestamp");
    let clock = FixedClock::new(at);
    let clock_port: Arc<dyn Clock> = Arc::new(clock.clone());
    let signer = Arc::new(RecordingSigner::default());
    let transport = Arc::new(FakeTransport::default());
    let revoker = Arc::new(RecordingRevoker::default());
    let manager = TunnelSessionManager::new(
        Arc::clone(&transport) as Arc<dyn TunnelTransport>,
        Arc::clone(&signer) as Arc<dyn NodeGrantSigner>,
        clock_port,
        default_config(),
    )
    .expect("manager builds")
    .with_revocation_notifier(Arc::clone(&revoker) as Arc<dyn SessionRevocationNotifier>);
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    let capability = manager
        .issue_capability(
            TunnelCapabilityRequest::new(
                owner_actor(owner, node),
                server.clone(),
                TunnelKind::Vnc,
                TunnelAction::Open,
            )
            .with_origin(Some(origin())),
        )
        .await
        .expect("the owner may mint a VNC capability");
    assert!(capability.token().starts_with("token:"));
    let claims = signer.claims();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].action(), "tunnel.vnc");
    assert!(claims[0].is_single_use());
    assert_eq!(
        transport.open_count(),
        0,
        "no panel tunnel stream is opened"
    );

    let instance = GrantInstance::new("vm", "leaf-abc").expect("instance");
    manager
        .validate_direct_session(capability.capability_id(), TunnelKind::Vnc, Some(&instance))
        .expect("the active capability validates");

    manager
        .on_permission_changed(owner)
        .await
        .expect("permission revocation runs");
    assert_eq!(
        manager.validate_direct_session(capability.capability_id(), TunnelKind::Vnc, None),
        Err(DomainError::Forbidden)
    );
    let notifications = revoker
        .revoked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].0, node);
    assert_eq!(notifications[0].1, capability.capability_id());
    assert_eq!(notifications[0].2, TunnelKind::Vnc);
    assert_eq!(notifications[0].3, "permission_changed");
}
