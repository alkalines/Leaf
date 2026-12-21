//! Capability minting and node transport request tests.

use crate::common::{
    Fixture, admin_actor, origin, owner_actor, public_key, request, server_on, unprovisioned_server,
};
use app_tunnel::{TunnelAction, TunnelKind, TunnelOpenRequest};
use domain_access::Permission;
use domain_nodes::NODE_GRANT_AUDIENCE;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

#[tokio::test]
async fn open_mints_a_scoped_single_use_capability_and_hands_the_token_to_the_node() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    let handle = fixture
        .manager
        .open(
            TunnelOpenRequest::new(
                owner_actor(owner, node),
                server.clone(),
                TunnelKind::File,
                TunnelAction::Read,
                public_key(),
            )
            .with_origin(Some(origin()))
            .with_resource("/srv/data.bin")
            .expect("a non-blank resource")
            .with_size(4096),
        )
        .await
        .expect("the owner may open a file stream");

    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), 1);
    let claims = &claims[0];

    assert_eq!(claims.audience(), NODE_GRANT_AUDIENCE);
    assert_eq!(claims.node_id(), node.to_string());
    let instance = claims
        .instance()
        .expect("the capability binds the instance");
    assert_eq!(instance.kind(), "vm");
    assert_eq!(instance.id(), "leaf-abc");
    assert_eq!(claims.action(), "tunnel.file");
    assert_eq!(claims.resource(), Some("/srv/data.bin"));
    assert_eq!(claims.max_size(), Some(4096));
    assert!(claims.is_single_use());
    assert_eq!(claims.expires_at() - claims.issued_at(), 60);
    assert_eq!(
        handle.session().capability_id(),
        claims.id().to_string(),
        "the active session records the capability id"
    );

    let opened = fixture.transport.opened();
    assert_eq!(opened.len(), 1);
    let opened = &opened[0];
    assert_eq!(opened.node_id(), node);
    assert_eq!(opened.public_key(), &public_key());
    assert_ne!(opened.stream_id(), 0);
    assert_eq!(opened.kind(), TunnelKind::File);
    assert_eq!(opened.capability_token(), format!("token:{}", claims.id()));
    assert_eq!(opened.instance(), instance);
    assert_eq!(opened.resource(), Some("/srv/data.bin"));
    assert_eq!(opened.size(), Some(4096));
}

#[tokio::test]
async fn every_stream_kind_mints_its_tunnel_action() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let root = admin_actor(UserId::new(), owner, node, &[Permission::RootAdmin]);

    for kind in TunnelKind::all() {
        fixture
            .open(root.clone(), &server, kind, TunnelAction::Open)
            .await
            .expect("a root admin may open every kind");
    }

    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), TunnelKind::all().len());
    for (claims, kind) in claims.iter().zip(TunnelKind::all()) {
        assert_eq!(claims.action(), kind.action());
        assert_eq!(claims.action(), format!("tunnel.{}", kind.as_str()));
    }
}

#[tokio::test]
async fn each_open_mints_a_fresh_single_use_capability() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");

    let first = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the first open succeeds");
    let second = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the second open succeeds");

    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), 2);
    assert_ne!(claims[0].id(), claims[1].id());
    assert_ne!(
        first.session().capability_id(),
        second.session().capability_id()
    );

    let opened = fixture.transport.opened();
    assert_ne!(opened[0].stream_id(), opened[1].stream_id());
    assert_ne!(opened[0].capability_token(), opened[1].capability_token());
    assert_eq!(
        opened[0].capability_token(),
        format!("token:{}", claims[0].id())
    );
    assert_eq!(
        opened[1].capability_token(),
        format!("token:{}", claims[1].id())
    );
}

#[tokio::test]
async fn a_server_without_a_provider_id_cannot_open_a_stream() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = unprovisioned_server(node, owner);

    let error = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect_err("there is no instance to bind the capability to");

    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(fixture.transport.open_count(), 0);
    assert_eq!(fixture.signer.sign_count(), 0);
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
}

#[tokio::test]
async fn a_transport_failure_does_not_register_a_session_or_audit_record() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    fixture.transport.fail_next_open();

    let error = fixture
        .manager
        .open(request(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        ))
        .await
        .expect_err("the node refused the stream");

    assert!(matches!(error, DomainError::Unavailable(_)));
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
    assert_eq!(fixture.manager.audit_records(), Vec::new());
}
