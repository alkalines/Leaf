//! Panel SFTP session authorization, capability minting, and endpoint tests.

use crate::common::{
    Fixture, GRANT_TTL_SECONDS, PANEL_ORIGIN, PROVIDER_ID, node_on, owner_access, server_on,
    stranger_access, subuser_access, unprovisioned_server,
};
use app_sftp::SftpAccount;
use app_tunnel::Origin;
use domain_access::ServerPermission;
use domain_nodes::{NODE_GRANT_AUDIENCE, NodeRepository};
use domain_servers::ServerRepository;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

async fn stored_server(fixture: &Fixture) -> (UserId, domain_nodes::Node, domain_servers::Server) {
    let owner = UserId::new();
    let node = node_on("10.0.0.5");
    fixture
        .nodes
        .create(&node)
        .await
        .expect("the node is stored");
    let server = server_on(node.id(), owner, PROVIDER_ID);
    fixture
        .servers
        .create(&server)
        .await
        .expect("the server is stored");
    fixture
        .access
        .grant(owner, server.id(), owner_access(owner, &server));
    (owner, node, server)
}

#[tokio::test]
async fn the_owner_opens_a_session_with_a_scoped_single_use_capability() {
    let fixture = Fixture::new();
    let (owner, node, server) = stored_server(&fixture).await;

    let grant = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect("the owner opens an SFTP session");

    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), 1);
    let claims = &claims[0];
    assert_eq!(claims.audience(), NODE_GRANT_AUDIENCE);
    assert_eq!(claims.node_id(), node.id().to_string());
    assert_eq!(claims.action(), "tunnel.sftp");
    let instance = claims
        .instance()
        .expect("the capability binds the server instance");
    assert_eq!(instance.kind(), "vm");
    assert_eq!(instance.id(), PROVIDER_ID);
    assert!(claims.is_single_use());
    assert_eq!(claims.expires_at() - claims.issued_at(), GRANT_TTL_SECONDS);
    assert_eq!(claims.resource(), None);
    assert_eq!(claims.max_size(), None);

    assert_eq!(grant.node_id(), node.id());
    assert_eq!(grant.endpoint().host(), "10.0.0.5");
    assert_eq!(grant.endpoint().port(), node.daemon_sftp_port());
    assert_eq!(
        grant.username().to_string(),
        format!("leaf-{owner}@{}", server.id())
    );
    assert_eq!(grant.username().account().as_str(), format!("leaf-{owner}"));
    assert_eq!(
        grant.expires_at(),
        fixture.now() + jiff::SignedDuration::from_secs(GRANT_TTL_SECONDS)
    );
    assert_eq!(grant.username().server_id(), server.id());
    assert_eq!(grant.capability_token(), format!("token:{}", claims.id()));
    assert_eq!(grant.capability_id(), claims.id().to_string());
    assert_eq!(grant.expires_at().as_second(), claims.expires_at());
}

#[tokio::test]
async fn the_node_sftp_alias_and_port_are_returned() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let mut node = node_on("10.0.0.5");
    node.set_daemon_sftp_port(2222).expect("a valid port");
    node.set_sftp_alias(Some("sftp.example.com".to_owned()));
    fixture
        .nodes
        .create(&node)
        .await
        .expect("the node is stored");
    let server = server_on(node.id(), owner, PROVIDER_ID);
    fixture
        .servers
        .create(&server)
        .await
        .expect("the server is stored");
    fixture
        .access
        .grant(owner, server.id(), owner_access(owner, &server));

    let grant = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect("the owner opens an SFTP session");

    assert_eq!(grant.endpoint().host(), "sftp.example.com");
    assert_eq!(grant.endpoint().port(), 2222);
}

#[tokio::test]
async fn a_subuser_holding_file_sftp_opens_a_session() {
    let fixture = Fixture::new();
    let (owner, node, server) = stored_server(&fixture).await;
    let subuser = UserId::new();
    fixture.access.grant(
        subuser,
        server.id(),
        subuser_access(subuser, owner, node.id(), &[ServerPermission::FileSftp]),
    );

    let grant = fixture
        .service
        .open_session(subuser, server.id(), None)
        .await
        .expect("file.sftp opens the session");

    assert_eq!(
        grant.username().account().as_str(),
        format!("leaf-{subuser}")
    );
    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), 1);
    assert_eq!(
        claims[0].instance().expect("the instance binding").id(),
        PROVIDER_ID
    );
}

#[tokio::test]
async fn a_subuser_without_file_sftp_is_forbidden_and_mints_nothing() {
    let fixture = Fixture::new();
    let (owner, node, server) = stored_server(&fixture).await;
    let subuser = UserId::new();
    fixture.access.grant(
        subuser,
        server.id(),
        subuser_access(subuser, owner, node.id(), &[ServerPermission::FileRead]),
    );

    let error = fixture
        .service
        .open_session(subuser, server.id(), None)
        .await
        .expect_err("file.read does not authorize SFTP");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn a_foreign_server_is_not_found_and_mints_nothing() {
    let fixture = Fixture::new();
    let (owner, node, server) = stored_server(&fixture).await;
    let stranger = UserId::new();
    fixture.access.grant(
        stranger,
        server.id(),
        stranger_access(stranger, owner, node.id()),
    );

    let error = fixture
        .service
        .open_session(stranger, server.id(), None)
        .await
        .expect_err("a stranger cannot see the server");

    assert_eq!(error, DomainError::not_found("server"));
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn an_unknown_server_is_not_found_and_mints_nothing() {
    let fixture = Fixture::new();
    let owner = UserId::new();

    let error = fixture
        .service
        .open_session(owner, ServerId::new(), None)
        .await
        .expect_err("an unknown server is refused");

    assert_eq!(error, DomainError::not_found("server"));
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn a_server_without_an_instance_is_not_minted() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = node_on("10.0.0.5");
    fixture
        .nodes
        .create(&node)
        .await
        .expect("the node is stored");
    let server = unprovisioned_server(node.id(), owner);
    fixture
        .servers
        .create(&server)
        .await
        .expect("the server is stored");
    fixture
        .access
        .grant(owner, server.id(), owner_access(owner, &server));

    let error = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect_err("a server without an instance cannot mint a capability");

    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn a_missing_node_is_not_found_and_mints_nothing() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node_id = NodeId::new();
    let server = server_on(node_id, owner, PROVIDER_ID);
    fixture
        .servers
        .create(&server)
        .await
        .expect("the server is stored");
    fixture
        .access
        .grant(owner, server.id(), owner_access(owner, &server));

    let error = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect_err("a server whose node is absent cannot mint a capability");

    assert_eq!(error, DomainError::not_found("node"));
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn a_foreign_origin_is_refused_and_mints_nothing() {
    let fixture = Fixture::new();
    let (owner, _, server) = stored_server(&fixture).await;
    let origin = Origin::new("https://evil.example").expect("a valid origin");

    let error = fixture
        .service
        .open_session(owner, server.id(), Some(origin))
        .await
        .expect_err("a foreign origin cannot mint a capability");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.signer.claims(), Vec::new());
}

#[tokio::test]
async fn the_panel_origin_is_accepted() {
    let fixture = Fixture::new();
    let (owner, _, server) = stored_server(&fixture).await;
    let origin = Origin::new(PANEL_ORIGIN).expect("a valid origin");

    let grant = fixture
        .service
        .open_session(owner, server.id(), Some(origin))
        .await
        .expect("the panel origin mints a capability");

    assert_ne!(grant.capability_token(), "");
}

#[tokio::test]
async fn each_open_mints_a_fresh_single_use_capability() {
    let fixture = Fixture::new();
    let (owner, _, server) = stored_server(&fixture).await;

    let first = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect("the first session mints a capability");
    fixture.advance(10);
    let second = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect("the second session mints a capability");

    let claims = fixture.signer.claims();
    assert_eq!(claims.len(), 2);
    assert_ne!(claims[0].id(), claims[1].id());
    assert!(
        claims
            .iter()
            .all(leaf_kernel::grants::GrantClaims::is_single_use)
    );
    assert_ne!(first.capability_token(), second.capability_token());
    assert_eq!(
        claims[1].expires_at() - claims[0].expires_at(),
        10,
        "the second capability expires ten seconds later"
    );
    assert_eq!(
        first.username().account().as_str(),
        SftpAccount::for_user(owner).as_str()
    );
}
