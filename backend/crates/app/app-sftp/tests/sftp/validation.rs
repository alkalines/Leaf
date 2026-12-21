//! Panel-side login and permission validation for node SFTP connects.

use crate::common::{
    Fixture, PROVIDER_ID, node_on, owner_access, server_on, stranger_access, subuser_access,
};
use app_sftp::{SftpAccount, SftpLoginCheck, SftpSessionGrant};
use domain_access::ServerPermission;
use domain_nodes::{Node, NodeRepository};
use domain_servers::{Server, ServerRepository};
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{NodeId, ServerId, UserId};

struct Scenario {
    fixture: Fixture,
    owner: UserId,
    node: Node,
    server: Server,
    grant: SftpSessionGrant,
}

async fn owner_scenario() -> Scenario {
    let fixture = Fixture::new();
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
    fixture.authenticator.add(owner);
    fixture
        .access
        .grant(owner, server.id(), owner_access(owner, &server));
    let grant = fixture
        .service
        .open_session(owner, server.id(), None)
        .await
        .expect("the owner opens an SFTP session");
    Scenario {
        fixture,
        owner,
        node,
        server,
        grant,
    }
}

fn instance(kind: &str, provider_id: &str) -> GrantInstance {
    GrantInstance::new(kind, provider_id).expect("a valid instance")
}

fn username(user: UserId, server_id: ServerId) -> String {
    format!("{}@{server_id}", SftpAccount::for_user(user))
}

#[tokio::test]
async fn the_owner_login_is_allowed_for_the_matching_node_and_instance() {
    let scenario = owner_scenario().await;
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(scenario.owner, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(decision.is_allowed());
    assert_eq!(decision.user_id(), Some(scenario.owner));
    assert_eq!(decision.server_id(), Some(scenario.server.id()));
    assert_eq!(decision.reason(), None);
}

#[tokio::test]
async fn an_unknown_account_is_denied() {
    let scenario = owner_scenario().await;
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(UserId::new(), scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.user_id(), None);
    assert_eq!(decision.server_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("account"))
    );
}

#[tokio::test]
async fn a_subuser_without_file_sftp_is_denied() {
    let scenario = owner_scenario().await;
    let subuser = UserId::new();
    scenario.fixture.authenticator.add(subuser);
    scenario.fixture.access.grant(
        subuser,
        scenario.server.id(),
        subuser_access(
            subuser,
            scenario.owner,
            scenario.node.id(),
            &[ServerPermission::FileRead],
        ),
    );
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(subuser, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.user_id(), None);
    assert_eq!(decision.server_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("file.sftp"))
    );
}

#[tokio::test]
async fn a_subuser_with_file_sftp_is_allowed() {
    let scenario = owner_scenario().await;
    let subuser = UserId::new();
    scenario.fixture.authenticator.add(subuser);
    scenario.fixture.access.grant(
        subuser,
        scenario.server.id(),
        subuser_access(
            subuser,
            scenario.owner,
            scenario.node.id(),
            &[ServerPermission::FileSftp],
        ),
    );
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(subuser, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(decision.is_allowed());
    assert_eq!(decision.user_id(), Some(subuser));
    assert_eq!(decision.server_id(), Some(scenario.server.id()));
}

#[tokio::test]
async fn a_server_on_another_node_is_denied() {
    let scenario = owner_scenario().await;
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(scenario.owner, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(NodeId::new(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.user_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("node"))
    );
}

#[tokio::test]
async fn a_capability_for_another_instance_is_denied() {
    let scenario = owner_scenario().await;
    for other in [
        instance("vm", "leaf-other"),
        instance("container", PROVIDER_ID),
    ] {
        let check = SftpLoginCheck::new(
            scenario.grant.capability_id(),
            username(scenario.owner, scenario.server.id()),
            other,
        )
        .expect("a valid login check");

        let decision = scenario
            .fixture
            .service
            .validate_login(scenario.node.id(), &check)
            .await
            .expect("the consult answers");

        assert!(!decision.is_allowed());
        assert_eq!(decision.user_id(), None);
        assert!(
            decision
                .reason()
                .is_some_and(|reason| reason.contains("capability"))
        );
    }
}

#[tokio::test]
async fn a_revoked_capability_is_denied() {
    let scenario = owner_scenario().await;
    scenario
        .fixture
        .tunnel
        .on_permission_changed(scenario.owner)
        .await
        .expect("the permission change revokes the capability");
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(scenario.owner, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.user_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("capability"))
    );
}

#[tokio::test]
async fn a_malformed_login_name_is_denied() {
    let scenario = owner_scenario().await;
    for username in [
        SftpAccount::for_user(scenario.owner).as_str().to_owned(),
        format!("{}@not-a-uuid", SftpAccount::for_user(scenario.owner)),
    ] {
        let check = SftpLoginCheck::new(
            scenario.grant.capability_id(),
            username,
            instance("vm", PROVIDER_ID),
        )
        .expect("a valid login check");

        let decision = scenario
            .fixture
            .service
            .validate_login(scenario.node.id(), &check)
            .await
            .expect("the consult answers");

        assert!(!decision.is_allowed());
        assert_eq!(decision.user_id(), None);
        assert!(
            decision
                .reason()
                .is_some_and(|reason| reason.contains("login"))
        );
    }
}

#[tokio::test]
async fn an_unknown_server_is_denied() {
    let scenario = owner_scenario().await;
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(scenario.owner, ServerId::new()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.server_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("server"))
    );
}

#[tokio::test]
async fn a_stranger_is_denied() {
    let scenario = owner_scenario().await;
    let stranger = UserId::new();
    scenario.fixture.authenticator.add(stranger);
    scenario.fixture.access.grant(
        stranger,
        scenario.server.id(),
        stranger_access(stranger, scenario.owner, scenario.node.id()),
    );
    let check = SftpLoginCheck::new(
        scenario.grant.capability_id(),
        username(stranger, scenario.server.id()),
        instance("vm", PROVIDER_ID),
    )
    .expect("a valid login check");

    let decision = scenario
        .fixture
        .service
        .validate_login(scenario.node.id(), &check)
        .await
        .expect("the consult answers");

    assert!(!decision.is_allowed());
    assert_eq!(decision.user_id(), None);
    assert!(
        decision
            .reason()
            .is_some_and(|reason| reason.contains("not accessible"))
    );
}
