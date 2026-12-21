//! Session registry, frame bridge, and close-path tests.

use crate::common::{Fixture, owner_actor, server_on};
use app_tunnel::{
    TunnelAction, TunnelCloseReason, TunnelFrame, TunnelKind, TunnelSessionId, TunnelSessionState,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

#[tokio::test]
async fn open_tracks_the_session_and_delegates_frames() {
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
        .expect("the owner may open a console");

    let session = handle.session().clone();
    assert_eq!(session.id(), handle.id());
    assert_eq!(session.user_id(), owner);
    assert_eq!(session.server_id(), server.id());
    assert_eq!(session.node_id(), node);
    assert_eq!(session.kind(), TunnelKind::Console);
    assert_ne!(session.capability_id(), "");
    assert_eq!(session.opened_at(), fixture.now());
    assert_eq!(
        session.expires_at().as_second() - session.opened_at().as_second(),
        3600
    );
    assert_eq!(session.state(), TunnelSessionState::Open);
    assert_eq!(fixture.manager.active_sessions(), vec![session.clone()]);

    let outbound = TunnelFrame::new(1, b"hello".to_vec(), false);
    fixture
        .manager
        .send_frame(session.id(), outbound.clone())
        .await
        .expect("the frame is delegated to the node stream");
    assert_eq!(fixture.transport.stream(0).sent(), vec![outbound]);

    let inbound = TunnelFrame::new(2, b"world".to_vec(), true);
    fixture.transport.stream(0).push_incoming(inbound.clone());
    let received = fixture
        .manager
        .recv(session.id())
        .await
        .expect("recv delegates")
        .expect("the frame is present");
    assert_eq!(received, inbound);

    fixture
        .manager
        .close(session.id())
        .await
        .expect("closing an active session succeeds");

    assert!(fixture.transport.stream(0).is_closed());
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
    assert!(fixture.manager.session(session.id()).is_none());

    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].session_id(), session.id());
    assert_eq!(audit[0].reason(), TunnelCloseReason::ClosedByClient);

    let error = fixture
        .manager
        .close(session.id())
        .await
        .expect_err("a closed session cannot be closed twice");
    assert_eq!(error, DomainError::not_found("tunnel session"));
}

#[tokio::test]
async fn dropping_the_browser_handle_cancels_the_node_stream() {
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
        .expect("the owner may open a console");
    let session_id = handle.id();

    drop(handle);

    let stream = fixture.transport.stream(0);
    assert!(stream.is_cancelled());
    assert_eq!(stream.cancel_calls(), 1);
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
    assert!(fixture.manager.session(session_id).is_none());

    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].session_id(), session_id);
    assert_eq!(audit[0].reason(), TunnelCloseReason::ClosedByClient);
    assert_eq!(audit[0].closed_at(), fixture.now());
}

#[tokio::test]
async fn closing_the_handle_closes_the_node_stream_once() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let handle = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Vnc,
            TunnelAction::Open,
        )
        .await
        .expect("the owner may open a VNC stream");
    let session_id = handle.id();

    handle.close().await.expect("the handle closes");

    let stream = fixture.transport.stream(0);
    assert!(stream.is_closed());
    assert_eq!(stream.close_calls(), 1);
    assert!(fixture.manager.session(session_id).is_none());
    assert_eq!(fixture.manager.audit_records().len(), 1);
    assert_eq!(
        stream.cancel_calls(),
        0,
        "the close path must not double-notify"
    );
}

#[tokio::test]
async fn frame_and_close_calls_on_an_unknown_session_are_not_found() {
    let fixture = Fixture::new();
    let unknown = TunnelSessionId::new();
    let frame = TunnelFrame::new(1, b"x".to_vec(), false);

    assert_eq!(
        fixture.manager.send_frame(unknown, frame).await,
        Err(DomainError::not_found("tunnel session"))
    );
    assert_eq!(
        fixture.manager.recv(unknown).await,
        Err(DomainError::not_found("tunnel session"))
    );
    assert_eq!(
        fixture.manager.close(unknown).await,
        Err(DomainError::not_found("tunnel session"))
    );
}
