//! Revocation on server, user, node, permission, and credential changes.

use crate::common::{Fixture, owner_actor, server_on, subuser_actor};
use app_tunnel::{TunnelAction, TunnelCloseReason, TunnelKind, TunnelSessionId};
use domain_access::ServerPermission;
use leaf_kernel::id::{NodeId, UserId};

fn sorted(mut ids: Vec<TunnelSessionId>) -> Vec<TunnelSessionId> {
    ids.sort();
    ids
}

#[tokio::test]
async fn revoke_server_closes_only_that_servers_sessions() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let other = UserId::new();
    let node = NodeId::new();
    let server_one = server_on(node, owner, "leaf-one");
    let server_two = server_on(node, owner, "leaf-two");

    let first = fixture
        .open(
            owner_actor(owner, node),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens server one");
    let second = fixture
        .open(
            subuser_actor(other, owner, node, &[ServerPermission::ControlConsole]),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("a subuser opens server one");
    let third = fixture
        .open(
            owner_actor(owner, node),
            &server_two,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens server two");

    let closed = fixture
        .manager
        .revoke_server(server_one.id())
        .await
        .expect("the revocation runs");

    assert_eq!(sorted(closed), sorted(vec![first.id(), second.id()]));
    assert!(fixture.transport.stream(0).is_closed());
    assert!(fixture.transport.stream(1).is_closed());
    assert!(!fixture.transport.stream(2).is_closed());
    assert!(!fixture.transport.stream(2).is_cancelled());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![third.session().clone()]
    );

    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 2);
    assert!(
        audit
            .iter()
            .all(|record| record.reason() == TunnelCloseReason::RevokedServer
                && record.server_id() == server_one.id())
    );
}

#[tokio::test]
async fn revoke_user_closes_only_that_users_sessions() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let other = UserId::new();
    let node = NodeId::new();
    let server_one = server_on(node, owner, "leaf-one");
    let server_two = server_on(node, owner, "leaf-two");

    let first = fixture
        .open(
            owner_actor(owner, node),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens server one");
    let second = fixture
        .open(
            owner_actor(owner, node),
            &server_two,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens server two");
    let third = fixture
        .open(
            subuser_actor(other, owner, node, &[ServerPermission::ControlConsole]),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the subuser opens server one");

    let closed = fixture
        .manager
        .revoke_user(owner)
        .await
        .expect("the revocation runs");

    assert_eq!(sorted(closed), sorted(vec![first.id(), second.id()]));
    assert!(fixture.transport.stream(0).is_closed());
    assert!(fixture.transport.stream(1).is_closed());
    assert!(!fixture.transport.stream(2).is_closed());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![third.session().clone()]
    );
    assert!(
        fixture
            .manager
            .audit_records()
            .iter()
            .all(|record| record.reason() == TunnelCloseReason::RevokedUser)
    );
}

#[tokio::test]
async fn revoke_node_closes_only_that_nodes_sessions() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let other = UserId::new();
    let node_one = NodeId::new();
    let node_two = NodeId::new();
    let server_one = server_on(node_one, owner, "leaf-one");
    let server_two = server_on(node_one, other, "leaf-two");
    let server_three = server_on(node_two, owner, "leaf-three");

    let first = fixture
        .open(
            owner_actor(owner, node_one),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a node-one stream");
    let second = fixture
        .open(
            owner_actor(other, node_one),
            &server_two,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the other owner opens a node-one stream");
    let third = fixture
        .open(
            owner_actor(owner, node_two),
            &server_three,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a node-two stream");

    let closed = fixture
        .manager
        .revoke_node(node_one)
        .await
        .expect("the revocation runs");

    assert_eq!(sorted(closed), sorted(vec![first.id(), second.id()]));
    assert!(fixture.transport.stream(0).is_closed());
    assert!(fixture.transport.stream(1).is_closed());
    assert!(!fixture.transport.stream(2).is_closed());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![third.session().clone()]
    );
    assert!(
        fixture
            .manager
            .audit_records()
            .iter()
            .all(|record| record.reason() == TunnelCloseReason::RevokedNode)
    );
}

#[tokio::test]
async fn a_permission_change_closes_only_that_users_streams() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let other = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-one");

    let first = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a stream");
    let second = fixture
        .open(
            subuser_actor(other, owner, node, &[ServerPermission::ControlConsole]),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the subuser opens a stream");

    let closed = fixture
        .manager
        .on_permission_changed(owner)
        .await
        .expect("the permission change hook runs");

    assert_eq!(closed, vec![first.id()]);
    assert!(fixture.transport.stream(0).is_closed());
    assert!(!fixture.transport.stream(1).is_closed());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![second.session().clone()]
    );
    let audit = fixture.manager.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].reason(), TunnelCloseReason::PermissionChanged);
    assert_eq!(audit[0].user_id(), owner);
}

#[tokio::test]
async fn a_credential_rotation_closes_only_that_nodes_streams() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let other = UserId::new();
    let node_one = NodeId::new();
    let node_two = NodeId::new();
    let server_one = server_on(node_one, owner, "leaf-one");
    let server_two = server_on(node_one, other, "leaf-two");
    let server_three = server_on(node_two, owner, "leaf-three");

    let first = fixture
        .open(
            owner_actor(owner, node_one),
            &server_one,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a node-one stream");
    let second = fixture
        .open(
            owner_actor(other, node_one),
            &server_two,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the other owner opens a node-one stream");
    let third = fixture
        .open(
            owner_actor(owner, node_two),
            &server_three,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner opens a node-two stream");

    let closed = fixture
        .manager
        .on_credential_rotated(node_one)
        .await
        .expect("the credential rotation hook runs");

    assert_eq!(sorted(closed), sorted(vec![first.id(), second.id()]));
    assert!(fixture.transport.stream(0).is_closed());
    assert!(fixture.transport.stream(1).is_closed());
    assert!(!fixture.transport.stream(2).is_closed());
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![third.session().clone()]
    );
    assert!(
        fixture
            .manager
            .audit_records()
            .iter()
            .all(|record| record.reason() == TunnelCloseReason::CredentialRotated)
    );
}

#[tokio::test]
async fn reopening_after_a_revocation_mints_a_fresh_capability() {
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
    let first_capability = first.session().capability_id().to_owned();
    let first_token = fixture.transport.opened()[0].capability_token().to_owned();

    fixture
        .manager
        .revoke_server(server.id())
        .await
        .expect("the revocation runs");

    let second = fixture
        .open(
            owner_actor(owner, node),
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        )
        .await
        .expect("the owner may open again after revocation");

    assert_ne!(second.session().capability_id(), first_capability);
    let opened = fixture.transport.opened();
    assert_eq!(opened.len(), 2);
    assert_ne!(opened[1].capability_token(), first_token);
    assert_eq!(
        fixture.manager.active_sessions(),
        vec![second.session().clone()]
    );
    assert!(fixture.transport.stream(0).is_closed());
    assert!(!fixture.transport.stream(1).is_closed());
    assert_eq!(fixture.manager.audit_records().len(), 1);

    drop(first);
    assert_eq!(
        fixture.manager.audit_records().len(),
        1,
        "dropping an already revoked handle must not duplicate the audit record"
    );
}
