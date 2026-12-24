//! Router tests for the daemon-facing `/api/remote/*` routes and the panel-side
//! effects they apply.

use std::collections::BTreeMap;

use app_backups::NewBackupHost;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{
    ServerPermission, ServerPermissionSet, Subuser, SubuserId, SubuserRepository as _,
};
use domain_backups::{
    Backup, BackupId, BackupRepository as _, RestoreId, RestoreRecord, RestoreRepository as _,
    RestoreStatus,
};
use domain_nodes::{Node, NodeRepository as _, NodeStatus};
use domain_servers::{
    Allocation, Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec, ServerStatus,
    Transfer, TransferStatus,
};
use domain_users::{ProfilePreferences, UserRepository as _};
use http_core::testing::Harness;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferId, UserId};
use serde_json::{Value, json};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_servers::router())
        .merge(http_remote::router(&harness.state))
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

async fn add_node(harness: &Harness, id: NodeId, name: &str) -> (NodeId, String) {
    let node = Node::new(
        id,
        name.to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let credential = harness
        .state
        .nodes
        .rotate_credential(id)
        .await
        .expect("a credential");
    (id, credential.token)
}

fn bearer(node: NodeId, token: &str) -> String {
    format!("Bearer {node}.{token}")
}

async fn call(
    harness: &Harness,
    app: &Router,
    method: &str,
    uri: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Response {
    if let Some(value) = authorization
        && let Some(rest) = value.strip_prefix("Bearer ")
        && let Some((node_text, _)) = rest.split_once('.')
        && let Ok(node) = node_text.parse::<NodeId>()
        && let Ok((request, session, request_id)) = harness
            .sealed_node_request(method, uri, node, value, body.clone())
            .await
    {
        let response = send(app, request).await;
        return harness
            .open_node_response(&session, &request_id, response)
            .await;
    }
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(value) = authorization {
        builder = builder.header("authorization", value);
    }
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

async fn body_json(response: Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a readable body");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

async fn create_server(harness: &Harness, owner: UserId, node: NodeId, name: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("running");
    harness.servers.create(&server).await.expect("stored");
    server
}

async fn create_installing(harness: &Harness, owner: UserId, node: NodeId) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "installing".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.start_install().expect("installing");
    harness.servers.create(&server).await.expect("stored");
    server
}

async fn create_restoring(harness: &Harness, owner: UserId, node: NodeId) -> Server {
    let mut server = create_server(harness, owner, node, "restoring").await;
    server.begin_restore().expect("restoring");
    harness.servers.update(&server).await.expect("updated");
    server
}

async fn create_allocation(harness: &Harness, node: NodeId, port: u16) -> AllocationId {
    let allocation = Allocation::new(
        AllocationId::new(),
        node,
        "10.0.0.5".parse().expect("an address"),
        port,
    );
    harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    allocation.id()
}

fn host_configuration() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("endpoint".to_owned(), "http://127.0.0.1:9000".to_owned()),
        ("bucket".to_owned(), "leaf-backups".to_owned()),
        ("access_key".to_owned(), "AKIAEXAMPLE".to_owned()),
        ("secret_key".to_owned(), "secret-key".to_owned()),
    ])
}

async fn create_host(
    harness: &Harness,
    schema: &str,
    nodes: Vec<NodeId>,
) -> domain_backups::BackupHost {
    let actor = app_backups::BackupActor {
        user_id: UserId::new(),
        is_admin: true,
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    };
    harness
        .state
        .backups
        .create_host(
            &actor,
            NewBackupHost {
                name: format!("host-{schema}"),
                schema: schema.to_owned(),
                configuration: host_configuration(),
                nodes,
            },
        )
        .await
        .expect("a host")
}

async fn create_pending_backup(
    harness: &Harness,
    server: &Server,
    host: &domain_backups::BackupHost,
) -> Backup {
    let backup = Backup::new_hosted(
        BackupId::new(),
        server.id(),
        host.id(),
        "nightly".to_owned(),
        Some(UserId::new()),
        harness.clock.now(),
    )
    .expect("a valid backup");
    harness
        .backup_records
        .create(&backup)
        .await
        .expect("stored");
    backup
}

async fn login(app: &Router, email: &str, password: &str) -> String {
    let response = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "identifier": email, "password": password }).to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login succeeds");
    response
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned()
}

async fn verify_email(harness: &Harness, user_id: UserId) {
    let mut user = harness
        .state
        .auth
        .find_user(user_id)
        .await
        .expect("the user");
    user.verify_email();
    harness.users.update(&user).await.expect("updated");
}

#[tokio::test]
async fn node_credentials_are_required_and_scoped_to_the_calling_node() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node_a, token_a) = add_node(&harness, known, "node-a").await;
    let (node_b, token_b) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = UserId::new();
    let server = create_server(&harness, owner, node_a, "mine").await;
    let app = app(&harness);
    let path = format!("/api/remote/servers/{}", server.id());

    let missing = call(&harness, &app, "GET", &path, None, None).await;
    assert_eq!(missing.status(), StatusCode::FORBIDDEN);
    let wrong = call(
        &harness,
        &app,
        "GET",
        &path,
        Some("Bearer leaf-dev-node.wrong"),
        None,
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let foreign = call(
        &harness,
        &app,
        "GET",
        &path,
        Some(&bearer(node_b, &token_b)),
        None,
    )
    .await;
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let allowed = call(
        &harness,
        &app,
        "GET",
        &path,
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let by_name = call(
        &harness,
        &app,
        "GET",
        &path,
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(by_name.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_rotated_node_token_is_refused_with_403() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let app = app(&harness);
    let rotated = harness
        .state
        .nodes
        .rotate_credential(node)
        .await
        .expect("a new token");
    let old = call(
        &harness,
        &app,
        "GET",
        "/api/remote/servers?page=0&per_page=50",
        Some(&bearer(node, &token)),
        None,
    )
    .await;
    assert_eq!(old.status(), StatusCode::FORBIDDEN);
    let new = call(
        &harness,
        &app,
        "GET",
        "/api/remote/servers?page=0&per_page=50",
        Some(&bearer(node, &rotated.token)),
        None,
    )
    .await;
    assert_eq!(new.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_boot_list_carries_only_the_calling_nodes_servers_and_configuration() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node_a, token_a) = add_node(&harness, known, "node-a").await;
    let (node_b, _token_b) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = UserId::new();
    let server_a = create_server(&harness, owner, node_a, "mine").await;
    create_server(&harness, owner, node_b, "other").await;
    let app = app(&harness);

    let response = call(
        &harness,
        &app,
        "GET",
        "/api/remote/servers?page=0&per_page=50",
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = body_json(response).await;
    let data = page["data"].as_array().expect("a list");
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["uuid"], server_a.id().to_string());
    assert_eq!(data[0]["settings"]["meta"]["name"], "mine");
    assert_eq!(data[0]["settings"]["uuid"], server_a.id().to_string());
    assert!(data[0]["process_configuration"].is_object());
    assert_eq!(page["meta"]["last_page"], 1);
    assert_eq!(page["meta"]["total"], 1);

    let empty_node = add_node(&harness, NodeId::new(), "node-c").await;
    let empty = call(
        &harness,
        &app,
        "GET",
        "/api/remote/servers?page=0&per_page=50",
        Some(&bearer(empty_node.0, &empty_node.1)),
        None,
    )
    .await;
    assert_eq!(body_json(empty).await["meta"]["last_page"], 1);
}

#[tokio::test]
async fn server_details_install_script_and_transfer_reads() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node_a, token_a) = add_node(&harness, known, "node-a").await;
    let (node_b, token_b) = add_node(&harness, NodeId::new(), "node-b").await;
    let (node_c, token_c) = add_node(&harness, NodeId::new(), "node-c").await;
    let owner = UserId::new();
    let server = create_server(&harness, owner, node_a, "mine").await;
    let app = app(&harness);

    let details = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/servers/{}", server.id()),
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(details.status(), StatusCode::OK);
    let details = body_json(details).await;
    assert_eq!(details["settings"]["meta"]["name"], "mine");
    assert!(details["process_configuration"].is_object());

    let install = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/servers/{}/install", server.id()),
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(install.status(), StatusCode::OK);
    let install = body_json(install).await;
    assert!(install["container_image"].is_string());
    assert!(install["entrypoint"].is_string());
    assert!(install["script"].is_string());

    let transfer = Transfer::new(
        TransferId::new(),
        server.id(),
        node_a,
        node_b,
        Vec::new(),
        Vec::new(),
        harness.clock.now(),
    );
    harness
        .state
        .transfer_repo
        .create(&transfer)
        .await
        .expect("stored");
    let new_node = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/servers/{}", server.id()),
        Some(&bearer(node_b, &token_b)),
        None,
    )
    .await;
    assert_eq!(new_node.status(), StatusCode::OK);
    let stranger = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/servers/{}", server.id()),
        Some(&bearer(node_c, &token_c)),
        None,
    )
    .await;
    assert_eq!(stranger.status(), StatusCode::FORBIDDEN);
    let unknown = call(
        &harness,
        &app,
        "GET",
        "/api/remote/servers/nope",
        Some(&bearer(node_a, &token_a)),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the install scenario covers success, reinstall failure, suspension, and a pending restore"
)]
async fn install_reports_update_state_and_start_a_pending_restore() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let owner = UserId::new();
    let server = create_installing(&harness, owner, node).await;
    let app = app(&harness);
    let auth = bearer(node, &token);

    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/install", server.id()),
        Some(&auth),
        Some(json!({ "successful": true, "reinstall": false })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let updated = harness
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(updated.status(), ServerStatus::Running);
    assert!(updated.is_installed());
    assert_eq!(updated.install_time(), Some(harness.clock.now()));

    let reinstall = create_server(&harness, owner, node, "reinstall").await;
    let mut probe = reinstall.clone();
    probe.start_install().expect("installing");
    harness.servers.update(&probe).await.expect("updated");
    let failed = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/install", reinstall.id()),
        Some(&auth),
        Some(json!({ "successful": false, "reinstall": true })),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        harness
            .servers
            .find_by_id(reinstall.id())
            .await
            .expect("lookup")
            .expect("present")
            .status(),
        ServerStatus::ReinstallFailed
    );

    let suspended = create_installing(&harness, owner, node).await;
    let mut suspended_probe = suspended.clone();
    suspended_probe.suspend().expect("suspended");
    harness
        .servers
        .update(&suspended_probe)
        .await
        .expect("updated");
    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/install", suspended.id()),
        Some(&auth),
        Some(json!({ "successful": true, "reinstall": false })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        harness
            .servers
            .find_by_id(suspended.id())
            .await
            .expect("lookup")
            .expect("present")
            .is_suspended()
    );

    let from_backup = create_installing(&harness, owner, node).await;
    let restore = RestoreRecord::pending(
        RestoreId::new(),
        from_backup.id(),
        Some(BackupId::new()),
        None,
        Some("archive.tar.gz".to_owned()),
        true,
        harness.clock.now(),
    );
    harness.restores.create(&restore).await.expect("stored");
    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/install", from_backup.id()),
        Some(&auth),
        Some(json!({ "successful": true, "reinstall": false })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let restored = harness
        .servers
        .find_by_id(from_backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restored.status(), ServerStatus::RestoringBackup);
    let record = harness
        .restores
        .list_by_server(from_backup.id())
        .await
        .expect("restores")
        .pop()
        .expect("a record");
    assert_eq!(record.status(), RestoreStatus::Running);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the reset scenario seeds every transient state the node restart must settle"
)]
async fn node_reset_clears_transient_states_fails_restores_and_transfers() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let (other, _other_token) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = UserId::new();
    let app = app(&harness);
    let auth = bearer(node, &token);

    let installing = create_installing(&harness, owner, node).await;
    let restoring = create_restoring(&harness, owner, node).await;
    let restore = RestoreRecord::pending(
        RestoreId::new(),
        restoring.id(),
        None,
        None,
        Some("archive.tar.gz".to_owned()),
        false,
        harness.clock.now(),
    );
    harness.restores.create(&restore).await.expect("stored");

    let mut failed_install = create_installing(&harness, owner, node).await;
    failed_install.fail_install("broken").expect("failed");
    harness
        .servers
        .update(&failed_install)
        .await
        .expect("updated");
    let mut suspended = create_server(&harness, owner, node, "suspended").await;
    suspended.suspend().expect("suspended");
    harness.servers.update(&suspended).await.expect("updated");
    let other_installing = create_installing(&harness, owner, other).await;

    let mut moved = create_server(&harness, owner, node, "moving").await;
    moved.begin_migrate(other).expect("migrating");
    harness.servers.update(&moved).await.expect("updated");
    let target_allocation = create_allocation(&harness, other, 30000).await;
    harness
        .servers
        .bind_allocation(target_allocation, moved.id())
        .await
        .expect("bound");
    let transfer = Transfer::new(
        TransferId::new(),
        moved.id(),
        node,
        other,
        vec![target_allocation],
        Vec::new(),
        harness.clock.now(),
    );
    harness
        .state
        .transfer_repo
        .create(&transfer)
        .await
        .expect("stored");

    let response = call(
        &harness,
        &app,
        "POST",
        "/api/remote/servers/reset",
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let installing = harness
        .servers
        .find_by_id(installing.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(installing.status(), ServerStatus::Running);
    assert!(!installing.is_conflict());

    let restoring = harness
        .servers
        .find_by_id(restoring.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restoring.status(), ServerStatus::Running);
    let restore = harness
        .restores
        .list_by_server(restoring.id())
        .await
        .expect("restores")
        .pop()
        .expect("a record");
    assert_eq!(restore.status(), RestoreStatus::Failed);
    assert!(
        restore
            .error()
            .is_some_and(|reason| reason.contains("node restarted"))
    );

    assert_eq!(
        harness
            .servers
            .find_by_id(failed_install.id())
            .await
            .expect("lookup")
            .expect("present")
            .status(),
        ServerStatus::InstallFailed
    );
    assert!(
        harness
            .servers
            .find_by_id(suspended.id())
            .await
            .expect("lookup")
            .expect("present")
            .is_suspended()
    );
    assert_eq!(
        harness
            .servers
            .find_by_id(other_installing.id())
            .await
            .expect("lookup")
            .expect("present")
            .status(),
        ServerStatus::Installing
    );
    let transfer = harness
        .state
        .transfer_repo
        .list()
        .await
        .expect("transfers")
        .into_iter()
        .find(|item| item.id() == transfer.id())
        .expect("the transfer");
    assert_eq!(transfer.status(), TransferStatus::Failed);
    assert!(
        harness
            .servers
            .find_allocation(target_allocation)
            .await
            .expect("lookup")
            .expect("present")
            .is_free()
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the transfer success scenario moves the server, allocations, and three backup cases"
)]
async fn transfer_success_moves_the_server_and_settles_backups() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (old_node, _old_token) = add_node(&harness, known, "node-a").await;
    let (new_node, new_token) = add_node(&harness, NodeId::new(), "node-b").await;
    let other_node = add_node(&harness, NodeId::new(), "node-c").await.0;
    let owner = UserId::new();
    let app = app(&harness);

    let mut server = create_server(&harness, owner, old_node, "mine").await;
    let old_allocation = create_allocation(&harness, old_node, 25565).await;
    harness
        .servers
        .bind_allocation(old_allocation, server.id())
        .await
        .expect("bound");
    let target_allocation = create_allocation(&harness, new_node, 25565).await;
    harness
        .servers
        .bind_allocation(target_allocation, server.id())
        .await
        .expect("bound");
    server.begin_migrate(new_node).expect("migrating");
    harness.servers.update(&server).await.expect("updated");

    let old_host = create_host(&harness, "s3", vec![old_node]).await;
    let other_host = create_host(&harness, "s3", vec![other_node]).await;
    let mut listed = create_pending_backup(&harness, &server, &old_host).await;
    listed.mark_successful("/backups/listed.tar.gz".to_owned(), 10);
    harness
        .backup_records
        .update(&listed)
        .await
        .expect("updated");
    let mut unlisted = create_pending_backup(&harness, &server, &old_host).await;
    unlisted.mark_successful("/backups/unlisted.tar.gz".to_owned(), 10);
    harness
        .backup_records
        .update(&unlisted)
        .await
        .expect("updated");
    let mut other = create_pending_backup(&harness, &server, &other_host).await;
    other.mark_successful("/backups/other.tar.gz".to_owned(), 10);
    harness
        .backup_records
        .update(&other)
        .await
        .expect("updated");

    let transfer = Transfer::new(
        TransferId::new(),
        server.id(),
        old_node,
        new_node,
        vec![target_allocation],
        vec![listed.id().to_string()],
        harness.clock.now(),
    );
    harness
        .state
        .transfer_repo
        .create(&transfer)
        .await
        .expect("stored");

    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/transfer/success", server.id()),
        Some(&bearer(new_node, &new_token)),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let moved = harness
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(moved.node_id(), new_node);
    assert_eq!(moved.status(), ServerStatus::Running);
    assert!(
        harness
            .servers
            .find_allocation(old_allocation)
            .await
            .expect("lookup")
            .expect("present")
            .is_free()
    );
    let primary = harness
        .servers
        .find_allocation(target_allocation)
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(primary.server_id(), Some(server.id()));
    assert!(primary.is_primary());

    assert!(
        harness
            .backup_records
            .find_by_id(listed.id())
            .await
            .expect("lookup")
            .is_some()
    );
    assert!(
        harness
            .backup_records
            .find_by_id(unlisted.id())
            .await
            .expect("lookup")
            .is_none()
    );
    assert!(
        harness
            .backup_records
            .find_by_id(other.id())
            .await
            .expect("lookup")
            .is_some()
    );
    let calls = harness.gateway.calls();
    assert!(
        calls
            .iter()
            .any(|call| call.starts_with("delete_backup fake-container")),
        "the old node is asked to delete its backup copy: {calls:?}"
    );
    assert!(
        calls.iter().any(|call| call == "delete:fake-container"),
        "the old node is asked to delete its server copy: {calls:?}"
    );
    let transfer = harness
        .state
        .transfer_repo
        .list()
        .await
        .expect("transfers")
        .into_iter()
        .find(|item| item.id() == transfer.id())
        .expect("the transfer");
    assert_eq!(transfer.status(), TransferStatus::Successful);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the transfer refusal scenario covers the old-node refusal, failure, and no-transfer conflict"
)]
async fn transfer_success_from_the_old_node_is_forbidden_and_failure_releases_reservations() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (old_node, old_token) = add_node(&harness, known, "node-a").await;
    let (new_node, new_token) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = UserId::new();
    let app = app(&harness);

    let mut server = create_server(&harness, owner, old_node, "mine").await;
    let target_allocation = create_allocation(&harness, new_node, 25565).await;
    harness
        .servers
        .bind_allocation(target_allocation, server.id())
        .await
        .expect("bound");
    server.begin_migrate(new_node).expect("migrating");
    harness.servers.update(&server).await.expect("updated");
    let transfer = Transfer::new(
        TransferId::new(),
        server.id(),
        old_node,
        new_node,
        vec![target_allocation],
        Vec::new(),
        harness.clock.now(),
    );
    harness
        .state
        .transfer_repo
        .create(&transfer)
        .await
        .expect("stored");

    let refused = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/transfer/success", server.id()),
        Some(&bearer(old_node, &old_token)),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        harness
            .state
            .transfer_repo
            .active_for_server(server.id())
            .await
            .expect("lookup")
            .expect("still active")
            .status(),
        TransferStatus::InProgress
    );

    let failed = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/transfer/failure", server.id()),
        Some(&bearer(new_node, &new_token)),
        None,
    )
    .await;
    assert_eq!(failed.status(), StatusCode::NO_CONTENT);
    let transfer = harness
        .state
        .transfer_repo
        .list()
        .await
        .expect("transfers")
        .into_iter()
        .find(|item| item.id() == transfer.id())
        .expect("the transfer");
    assert_eq!(transfer.status(), TransferStatus::Failed);
    assert!(
        harness
            .servers
            .find_allocation(target_allocation)
            .await
            .expect("lookup")
            .expect("present")
            .is_free()
    );
    assert_eq!(
        harness
            .servers
            .find_by_id(server.id())
            .await
            .expect("lookup")
            .expect("present")
            .node_id(),
        old_node
    );

    let without_transfer = create_server(&harness, owner, old_node, "idle").await;
    for state in ["success", "failure"] {
        let response = call(
            &harness,
            &app,
            "POST",
            &format!(
                "/api/remote/servers/{}/transfer/{state}",
                without_transfer.id()
            ),
            Some(&bearer(old_node, &old_token)),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
}

#[tokio::test]
async fn container_status_is_reported_while_fresh_and_discarded_when_stale() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let owner = UserId::new();
    let mut server = create_server(&harness, owner, node, "mine").await;
    server.mark_stopped().expect("stopped");
    harness.servers.update(&server).await.expect("updated");
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let auth = bearer(node, &token);

    let posted = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/servers/{}/container/status", server.id()),
        Some(&auth),
        Some(json!({ "data": { "previous_state": "offline", "new_state": "running" } })),
    )
    .await;
    assert_eq!(posted.status(), StatusCode::NO_CONTENT);

    let viewed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", server.id()))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(viewed.status(), StatusCode::OK);
    assert_eq!(body_json(viewed).await["status"], "running");

    harness.fixed_clock.advance(31);
    let viewed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", server.id()))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(body_json(viewed).await["status"], "stopped");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the backup scenario covers upload parts, completion, notifications, refusals, and failure"
)]
async fn backup_upload_parts_reports_notify_and_store_the_server_configuration() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let (foreign_node, foreign_token) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    verify_email(&harness, owner.id()).await;
    harness.notification_settings.set_mail_enabled(true);
    let server = create_server(&harness, owner.id(), node, "mine").await;
    harness
        .state
        .notifications
        .update_preferences(owner.id(), server.id(), true, false)
        .await
        .expect("preferences");
    let host = create_host(&harness, "s3", vec![node]).await;
    let backup = create_pending_backup(&harness, &server, &host).await;
    let app = app(&harness);
    let auth = bearer(node, &token);
    let foreign = bearer(foreign_node, &foreign_token);

    let parts = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/backups/{}?size=12582912", backup.id()),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(parts.status(), StatusCode::OK);
    let body = body_json(parts).await;
    let urls = body["parts"].as_array().expect("a parts array");
    assert_eq!(urls.len(), 3);
    assert_eq!(body["part_size"], 5 * 1024 * 1024);
    assert_eq!(body["max_concurrent_uploads"], 5);
    assert!(
        urls.iter()
            .all(|url| url.as_str().expect("a url").contains("X-Amz-Signature="))
    );
    assert_ne!(harness.archive_transport.started().len(), 0);

    let foreign_parts = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/backups/{}?size=1024", backup.id()),
        Some(&foreign),
        None,
    )
    .await;
    assert_eq!(foreign_parts.status(), StatusCode::FORBIDDEN);

    let report = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}", backup.id()),
        Some(&auth),
        Some(json!({
            "checksum": "abc123",
            "checksum_type": "sha1",
            "size": 4096,
            "successful": true,
            "parts": [{ "etag": "\"etag-1\"", "part_number": 1 }],
        })),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    let stored = harness
        .backup_records
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), &domain_backups::BackupStatus::Successful);
    assert_eq!(stored.size_bytes(), 4096);
    assert_eq!(stored.checksum(), Some("abc123"));
    assert_eq!(stored.completed_at(), Some(harness.clock.now()));
    assert_eq!(
        stored.archive_path(),
        Some(format!("{}/{}.tar.gz", server.id(), backup.id()).as_str())
    );
    let configuration = stored.configuration().expect("the server configuration");
    assert_eq!(configuration["name"], "mine");
    assert!(
        harness
            .archive_transport
            .completed()
            .iter()
            .any(|(_, upload, parts)| upload.as_str() == "upload-1" && parts.len() == 1)
    );
    assert!(
        harness
            .mailer
            .messages()
            .iter()
            .any(|message| message.to == "owner@example.com")
    );

    let completed = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/backups/{}?size=1024", backup.id()),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(completed.status(), StatusCode::CONFLICT);

    let foreign_report = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}", backup.id()),
        Some(&foreign),
        Some(json!({ "successful": true })),
    )
    .await;
    assert_eq!(foreign_report.status(), StatusCode::FORBIDDEN);

    let unknown = call(
        &harness,
        &app,
        "GET",
        "/api/remote/backups/not-a-backup?size=1024",
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let local_host = create_host(&harness, "node_local", vec![node]).await;
    let local_backup = create_pending_backup(&harness, &server, &local_host).await;
    let local = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/backups/{}?size=1024", local_backup.id()),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(local.status(), StatusCode::BAD_REQUEST);

    let failing = create_pending_backup(&harness, &server, &host).await;
    let parts = call(
        &harness,
        &app,
        "GET",
        &format!("/api/remote/backups/{}?size=1024", failing.id()),
        Some(&auth),
        None,
    )
    .await;
    assert_eq!(parts.status(), StatusCode::OK);
    let report = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}", failing.id()),
        Some(&auth),
        Some(json!({ "successful": false })),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    let stored = harness
        .backup_records
        .find_by_id(failing.id())
        .await
        .expect("lookup")
        .expect("present");
    assert!(matches!(
        stored.status(),
        domain_backups::BackupStatus::Failed(_)
    ));
    assert_eq!(stored.size_bytes(), 0);
    assert!(!stored.is_locked());
    assert_ne!(harness.archive_transport.aborted().len(), 0);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the restore scenario covers success, failure, notifications, and the foreign-node refusal"
)]
async fn restore_reports_clear_the_restoring_state_and_notify() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let (foreign_node, foreign_token) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    verify_email(&harness, owner.id()).await;
    harness.notification_settings.set_mail_enabled(true);
    let server = create_server(&harness, owner.id(), node, "mine").await;
    let host = create_host(&harness, "s3", vec![node]).await;
    let mut backup = create_pending_backup(&harness, &server, &host).await;
    backup.mark_successful("archive.tar.gz".to_owned(), 1024);
    harness
        .backup_records
        .update(&backup)
        .await
        .expect("updated");
    let mut restoring = server.clone();
    restoring.begin_restore().expect("restoring");
    harness.servers.update(&restoring).await.expect("updated");
    let restore = RestoreRecord::pending(
        RestoreId::new(),
        server.id(),
        Some(backup.id()),
        Some(host.id()),
        Some("archive.tar.gz".to_owned()),
        false,
        harness.clock.now(),
    );
    harness.restores.create(&restore).await.expect("stored");
    let app = app(&harness);
    let auth = bearer(node, &token);

    let foreign = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}/restore", backup.id()),
        Some(&bearer(foreign_node, &foreign_token)),
        Some(json!({ "successful": true })),
    )
    .await;
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);

    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}/restore", backup.id()),
        Some(&auth),
        Some(json!({ "successful": true })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let server_now = harness
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(server_now.status(), ServerStatus::Running);
    let record = harness
        .restores
        .list_by_server(server.id())
        .await
        .expect("restores")
        .pop()
        .expect("a record");
    assert_eq!(record.status(), RestoreStatus::Completed);
    assert_eq!(
        harness
            .backup_records
            .find_by_id(backup.id())
            .await
            .expect("lookup")
            .expect("present")
            .status(),
        &domain_backups::BackupStatus::Restored
    );
    assert!(
        harness
            .mailer
            .messages()
            .iter()
            .any(|message| message.subject.contains("restore completed"))
    );

    let mut failing_backup = create_pending_backup(&harness, &server, &host).await;
    failing_backup.mark_successful("archive-2.tar.gz".to_owned(), 1024);
    harness
        .backup_records
        .update(&failing_backup)
        .await
        .expect("updated");
    let mut restoring = server_now.clone();
    restoring.begin_restore().expect("restoring");
    harness.servers.update(&restoring).await.expect("updated");
    let failed_restore = RestoreRecord::pending(
        RestoreId::new(),
        server.id(),
        Some(failing_backup.id()),
        Some(host.id()),
        Some("archive-2.tar.gz".to_owned()),
        false,
        harness.clock.now(),
    );
    harness
        .restores
        .create(&failed_restore)
        .await
        .expect("stored");
    let response = call(
        &harness,
        &app,
        "POST",
        &format!("/api/remote/backups/{}/restore", failing_backup.id()),
        Some(&auth),
        Some(json!({ "successful": false })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let server_now = harness
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(server_now.status(), ServerStatus::Running);
    let record = harness
        .restores
        .list_by_server(server.id())
        .await
        .expect("restores")
        .pop()
        .expect("a record");
    assert_eq!(record.status(), RestoreStatus::Failed);
    assert!(
        harness
            .mailer
            .messages()
            .iter()
            .any(|message| message.subject.contains("restore failed"))
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the SFTP scenario covers owner, key, subuser, denial activity, and throttling"
)]
async fn sftp_authentication_checks_owner_subuser_keys_denial_and_throttle() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let member = harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let denied = harness
        .state
        .auth
        .register("denied@example.com", "pw")
        .await
        .expect("registers");
    let stranger = harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    let server = create_server(&harness, owner.id(), node, "mine").await;
    harness
        .subusers
        .create(&Subuser::new(
            SubuserId::new(),
            server.id(),
            member.id(),
            ServerPermissionSet::new([ServerPermission::FileRead, ServerPermission::FileSftp]),
        ))
        .await
        .expect("subuser");
    harness
        .subusers
        .create(&Subuser::new(
            SubuserId::new(),
            server.id(),
            denied.id(),
            ServerPermissionSet::new([ServerPermission::FileRead]),
        ))
        .await
        .expect("subuser");
    let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAItest owner@host";
    harness
        .state
        .auth
        .update_profile(
            owner.id(),
            ProfilePreferences::with_extras(
                None,
                None,
                None,
                None,
                None,
                Some(json!({ "ssh_keys": [key] })),
            )
            .expect("preferences"),
        )
        .await
        .expect("profile");
    let app = app(&harness);
    let auth = bearer(node, &token);

    let owner_login = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("owner.{}", server.short_id()),
            "password": "pw",
            "ip": "127.0.0.1",
        })),
    )
    .await;
    assert_eq!(owner_login.status(), StatusCode::OK);
    let body = body_json(owner_login).await;
    assert_eq!(body["server"], server.id().to_string());
    assert_eq!(body["user"], "owner");
    assert_eq!(body["permissions"], json!(["*"]));

    let key_login = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "public_key",
            "username": format!("owner.{}", server.id()),
            "password": key,
        })),
    )
    .await;
    assert_eq!(key_login.status(), StatusCode::OK);

    let member_login = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("member.{}", server.short_id()),
            "password": "pw",
        })),
    )
    .await;
    assert_eq!(member_login.status(), StatusCode::OK);
    let body = body_json(member_login).await;
    assert!(
        body["permissions"]
            .as_array()
            .expect("permissions")
            .iter()
            .any(|permission| permission == "file.sftp")
    );

    let denied_login = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("denied.{}", server.short_id()),
            "password": "pw",
            "ip": "127.0.0.1",
        })),
    )
    .await;
    assert_eq!(denied_login.status(), StatusCode::FORBIDDEN);
    let page = domain_audit::AuditRepository::query_activity(
        harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerSftpDenied),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].subjects(),
        &[domain_audit::AuditSubject::server(server.id(), None)]
    );
    assert_eq!(records[0].properties()["user"], "denied");

    let stranger_login = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("stranger.{}", server.short_id()),
            "password": "pw",
            "ip": "127.0.0.1",
        })),
    )
    .await;
    assert_eq!(stranger_login.status(), StatusCode::FORBIDDEN);
    let page = domain_audit::AuditRepository::query_activity(
        harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerSftpDenied),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    let records = page.entries();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].properties()["user"], "stranger");
    assert_eq!(
        records[0].actor().and_then(domain_audit::Actor::user_id),
        Some(stranger.id())
    );

    let wrong = json!({
        "type": "password",
        "username": format!("member.{}", server.short_id()),
        "password": "wrong",
    });
    for _ in 0..5 {
        let response = call(
            &harness,
            &app,
            "POST",
            "/api/remote/sftp/auth",
            Some(&auth),
            Some(wrong.clone()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let throttled = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(wrong.clone()),
    )
    .await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    harness.fixed_clock.advance(61);
    let after_window = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(wrong),
    )
    .await;
    assert_eq!(after_window.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn remote_activity_is_ingested_for_the_calling_nodes_servers() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let (other, _) = add_node(&harness, NodeId::new(), "node-b").await;
    let owner = UserId::new();
    let server = create_server(&harness, owner, node, "mine").await;
    let foreign = create_server(&harness, owner, other, "other").await;
    let app = app(&harness);
    let auth = bearer(node, &token);

    let response = call(
        &harness,
        &app,
        "POST",
        "/api/remote/activity",
        Some(&auth),
        Some(json!({
            "data": [
                {
                    "event": "server:power.start",
                    "server": server.id().to_string(),
                    "properties": { "action": "start" }
                },
                {
                    "event": "server:power.start",
                    "server": foreign.id().to_string(),
                    "properties": { "action": "start" }
                }
            ]
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let page = domain_audit::AuditRepository::query_activity(
        harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerPowerStart),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].subjects(),
        &[domain_audit::AuditSubject::server(server.id(), None)]
    );
}

#[tokio::test]
async fn unknown_remote_paths_answer_404_naming_the_path() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (_node, token) = add_node(&harness, known, "node-a").await;
    let app = app(&harness);
    let response = call(
        &harness,
        &app,
        "GET",
        "/api/remote/unknown/path",
        Some(&format!("Bearer node-a.{token}")),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["errors"][0]["code"], "NotImplemented");
}

#[test]
fn document_includes_every_remote_path() {
    let document = serde_json::to_value(http_remote::document()).expect("serializes");
    let paths = document["paths"].as_object().expect("paths");
    for path in [
        "/api/remote/servers",
        "/api/remote/servers/reset",
        "/api/remote/servers/{uuid}",
        "/api/remote/servers/{uuid}/install",
        "/api/remote/servers/{uuid}/archive",
        "/api/remote/servers/{uuid}/transfer/{state}",
        "/api/remote/servers/{uuid}/container/status",
        "/api/remote/activity",
        "/api/remote/sftp/auth",
        "/api/remote/backups/{backup}",
        "/api/remote/backups/{backup}/restore",
    ] {
        assert!(paths.contains_key(path), "the document misses {path}");
    }
}

#[tokio::test]
async fn remote_activity_dispatches_each_webhook_once() {
    use domain_operations::NewWebhook;

    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let owner = UserId::new();
    let server = create_server(&harness, owner, node, "mine").await;
    harness
        .state
        .webhooks
        .create(NewWebhook {
            name: "power".to_owned(),
            description: None,
            endpoint: "https://power.example.test/hook".to_owned(),
            events: vec!["server:power.start".to_owned()],
            webhook_type: "generic".to_owned(),
            payload_template: None,
            headers: BTreeMap::new(),
            secret: "s3cret".to_owned(),
            scope: domain_audit::EventScope::Server,
            server_id: Some(server.id()),
        })
        .await
        .expect("webhook created");
    let app = app(&harness);
    let response = call(
        &harness,
        &app,
        "POST",
        "/api/remote/activity",
        Some(&bearer(node, &token)),
        Some(json!({
            "data": [{
                "event": "server:power.start",
                "server": server.id().to_string(),
                "properties": { "action": "start" }
            }]
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    harness.webhook_dispatcher.wait_for_attempts(1).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        harness.webhook_dispatcher.attempts(),
        1,
        "daemon activity dispatches once through the activity hook"
    );
}

#[tokio::test]
async fn sftp_auth_answers_a_node_credential_and_records_invalid_credentials() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let (node, token) = add_node(&harness, known, "node-a").await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let server = create_server(&harness, owner.id(), node, "mine").await;
    let app = app(&harness);
    let auth = bearer(node, &token);

    let wrong = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("owner.{}", server.short_id()),
            "password": "wrong",
            "ip": "127.0.0.1",
        })),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

    let accepted = call(
        &harness,
        &app,
        "POST",
        "/api/remote/sftp/auth",
        Some(&auth),
        Some(json!({
            "type": "password",
            "username": format!("owner.{}", server.short_id()),
            "password": "pw",
        })),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);

    let page = domain_audit::AuditRepository::query_activity(
        harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerSftpDenied),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].properties()["username"],
        format!("owner.{}", server.short_id())
    );
    assert_eq!(records[0].properties()["reason"], "invalid credentials");
    assert!(
        records[0]
            .actor()
            .and_then(domain_audit::Actor::user_id)
            .is_none()
    );
}
