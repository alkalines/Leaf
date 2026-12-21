//! Router tests: no session is `401`, a non-admin on an admin route is `403`.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::RoleRepository as _;
use domain_nodes::config_revision::{
    DataRoot, DataRootPurpose, DesiredConfigDraft, FeaturesConfig, FirewallConfig, FirewallToggles,
    NetworkSpec, PoolSpec, RevisionApplyStatus, UpnpConfig,
};
use domain_nodes::{
    AppliedConfigStatus, CapabilityOperation, CapabilityScope, CapabilityState,
    FirewallEnforcement, InstanceKind, NodeCapabilities, NodeConfigRevision,
    NodeConfigRevisionRepository as _, NodeHealth, NodeObservedState, NodeRepository as _,
    ObservedAppliedConfig, ObservedDataRoot, ObservedInstance, ObservedLifecycle,
};
use domain_servers::ServerRepository;
use domain_servers::{
    BatchItem, BatchItemStatus, BatchStatus, TransferBatch, TransferBatchRepository as _,
};
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use leaf_kernel::id::ServerId;
use std::collections::BTreeMap;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

/// The app as `bins/api` assembles it: the resource routers, the session layer,
/// and one state.
fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_nodes::router())
        .merge(http_servers::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

/// Log in and return the `Set-Cookie` value, minus its attributes.
async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{email}","password":"{password}"}}"#);
    let response = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK, "login succeeds");

    let cookie = response
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .to_owned();

    cookie
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned()
}

#[tokio::test]
async fn a_request_without_a_session_gets_401() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .expect("a problem document"),
        "application/problem+json"
    );
}

#[tokio::test]
async fn a_non_admin_on_an_admin_route_gets_403() {
    let harness = Harness::new(NodeId::new());
    // The first account is the administrator, so the second one is a plain user.
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");

    let app = app(&harness);
    let cookie = login(&app, "plain@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_administrator_reaches_the_admin_route() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;

    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_node_that_hosts_a_server_cannot_be_deleted() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;

    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let node_id = node["id"].as_str().expect("an id").to_owned();

    // A server on that node, stored directly: the point here is the deletion
    // rule, not the provisioning flow.
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let server = domain_servers::Server::new(
        leaf_kernel::id::ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        node_id.parse().expect("a node id"),
        "mine".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    harness.servers.create(&server).await.expect("stored");

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .expect("a problem document"),
        "application/problem+json"
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the test registers an account, creates a node and server, reserves an allocation, and checks the deletion guard"
)]
async fn a_node_in_a_transfer_batch_cannot_be_deleted() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let source_id: NodeId = node["id"].as_str().expect("an id").parse().expect("id");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let server = domain_servers::Server::new(
        leaf_kernel::id::ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        source_id,
        "mine".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    harness.servers.create(&server).await.expect("stored");

    let target_id = NodeId::new();
    let mut target = domain_nodes::Node::new(
        target_id,
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("node");
    target
        .set_capacity_details(8, 4096, 100, 0, 0, 0)
        .expect("capacity");
    harness.nodes.create(&target).await.expect("stored");
    let allocation = domain_servers::Allocation::new(
        leaf_kernel::id::AllocationId::new(),
        target_id,
        "10.0.0.6".parse().expect("ip"),
        25565,
    );
    harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");

    let started = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{source_id}/transfer-batches"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"target_node":"{target_id}","servers":["{}"]}}"#,
                server.id()
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    let guarded = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/nodes/{target_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(guarded.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_persisted_transfer_batch_blocks_node_deletion() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let node = domain_nodes::Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let batch = TransferBatch::new(
        leaf_kernel::id::TransferBatchId::new(),
        NodeId::new(),
        node.id(),
        vec![BatchItem {
            server_id: ServerId::new(),
            status: BatchItemStatus::Queued,
            was_running: false,
            error: None,
            started_at: None,
            allocations: Vec::new(),
            backups: Vec::new(),
        }],
        "2026-12-17T12:00:00Z".parse().expect("a valid instant"),
    );
    harness
        .transfer_batches
        .create(&batch)
        .await
        .expect("stored");

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/nodes/{}", node.id()))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
}

/// The allocation routes live under the same `/api/v1` prefix as the rest of the
/// panel's surface. A client generated from the document addresses them there,
/// so a route registered without the prefix is a 404 in production even though
/// the handler works.
#[tokio::test]
async fn the_allocation_routes_are_under_the_api_prefix() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;

    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let node_id = node["id"].as_str().expect("an id").to_owned();

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"ip":"10.0.0.5","port":25565}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        added.status(),
        StatusCode::CREATED,
        "the allocation is added"
    );

    let listed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/allocations"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK, "the list answers");
}

#[tokio::test]
async fn allocation_creation_is_rate_limited_per_user() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        domain_settings::RateLimitActionSetting::AllocationCreate,
        domain_settings::RateLimitSetting::new(1, 60).expect("valid"),
    );
    harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            rate_limits: Some(limits),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    harness
        .state
        .apply_panel_settings(&harness.state.settings.current_panel_settings())
        .expect("applied");

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let node = node_json(created).await;
    let node_id = node["id"].as_str().expect("id").to_owned();

    let first = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"ip":"10.0.0.5","port":25565}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);

    let limited = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"ip":"10.0.0.5","port":25566}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = node_json(limited).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    harness.fixed_clock.advance(61);
    let bulk = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"address":"203.0.113.10:27015-27016"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bulk.status(), StatusCode::CREATED);
    let bulk_limited = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"address":"203.0.113.10:27017"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bulk_limited.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn allocation_admin_fields_are_stored_and_returned() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let node_id = node["id"].as_str().expect("an id").to_owned();

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"ip":"10.0.0.5","port":25565,"notes":"reserved for lobby","locked":true,"show_port":false}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(added.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let allocation: serde_json::Value = serde_json::from_slice(&body).expect("an allocation");
    assert_eq!(allocation["notes"], "reserved for lobby");
    assert_eq!(allocation["locked"], true);
    assert_eq!(allocation["show_port"], false);

    let id = allocation["id"].as_str().expect("an id").to_owned();
    let fetched = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/allocations/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(fetched.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let allocation: serde_json::Value = serde_json::from_slice(&body).expect("an allocation");
    assert_eq!(allocation["notes"], "reserved for lobby");
    assert_eq!(allocation["locked"], true);
    assert_eq!(allocation["show_port"], false);
    assert_eq!(allocation["address"], "10.0.0.5");
}

/// A regular user creates servers, so they need to know where one can go. The
/// administrative list stays admin-only; this read carries no address.
#[tokio::test]
async fn a_regular_user_can_read_the_placement_list() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;

    let app = app(&harness);
    let admin = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &admin)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let user = login(&app, "user@example.com", "pw").await;

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/placement?name=node-a&per_page=1&sort=name&direction=desc")
            .header("cookie", &user)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);

    let body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let nodes: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    assert_eq!(nodes["data"][0]["name"], "node-a");
    assert_eq!(nodes["meta"]["page"], 1);
    assert_eq!(nodes["meta"]["per_page"], 1);
    assert_eq!(nodes["meta"]["total"], 1);
    assert!(
        nodes["data"][0].get("hostname").is_none(),
        "the placement read carries no address"
    );
}

/// A regular user picks a container allocation from the node's free ports, so
/// the read is open to any session that can see the node and omits bound ports.
#[expect(
    clippy::too_many_lines,
    reason = "the scenario seeds a visible and a restricted node, free and bound allocations, and checks both callers"
)]
#[tokio::test]
async fn a_regular_user_lists_only_free_allocations_of_a_visible_node() {
    use domain_servers::Allocation;
    use leaf_kernel::id::{AllocationId, RoleId, ServerId};

    let harness = Harness::new(NodeId::new());
    let node = domain_nodes::Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "host.docker.internal".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let other = domain_nodes::Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&other).await.expect("stored");

    let free = Allocation::new(
        AllocationId::new(),
        node.id(),
        "0.0.0.0".parse().expect("ip"),
        25565,
    );
    harness
        .servers
        .create_allocation(&free)
        .await
        .expect("stored");
    let bound = Allocation::new(
        AllocationId::new(),
        node.id(),
        "10.0.0.5".parse().expect("ip"),
        25566,
    );
    harness
        .servers
        .create_allocation(&bound)
        .await
        .expect("stored");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let server = domain_servers::Server::new(
        ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        node.id(),
        "mine".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    harness.servers.create(&server).await.expect("stored");
    harness
        .servers
        .bind_allocation(bound.id(), server.id())
        .await
        .expect("bound");

    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let restricted = harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    let role = domain_access::Role::new(
        RoleId::new(),
        "other-node".to_owned(),
        std::collections::BTreeSet::from([
            domain_access::Permission::NodeList,
            domain_access::Permission::NodeView,
        ]),
        Some(std::collections::BTreeSet::from([other.id()])),
    )
    .expect("a valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign(restricted.id(), role.id())
        .await
        .expect("assigned");

    let app = app(&harness);
    let user_cookie = login(&app, "user@example.com", "pw").await;
    let restricted_cookie = login(&app, "restricted@example.com", "pw").await;

    let listed = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/allocations/available?node_id={}",
                node.id()
            ))
            .header("cookie", &user_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    let rows = page["data"].as_array().expect("a list");
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["id"], free.id().to_string());
    assert_eq!(rows[0]["address"], "host.docker.internal:25565");

    let invisible = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/allocations/available?node_id={}",
                node.id()
            ))
            .header("cookie", &restricted_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(invisible.status(), StatusCode::NOT_FOUND);
}

/// The administrative list stays closed to a regular user.
#[tokio::test]
async fn the_administrative_node_list_stays_admin_only() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;

    let app = app(&harness);
    let admin = login(&app, "admin@example.com", "pw").await;
    let _ = admin;

    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let user = login(&app, "user@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .header("cookie", &user)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn logging_in_and_reading_the_current_session_round_trips() {
    let harness = Harness::new(NodeId::new());
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(owner.id()).await;

    let app = app(&harness);
    let cookie = login(&app, "owner@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let text = String::from_utf8(body.to_vec()).expect("utf-8");

    assert!(text.contains("owner@example.com"), "{text}");
    assert!(text.contains("\"is_admin\":true"), "{text}");
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers list, view, deployable, and bulk power on a restricted node set"
)]
#[tokio::test]
async fn a_node_restricted_user_lists_only_their_node_and_gets_404_elsewhere() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let restricted = harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    let app = app(&harness);
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let restricted_cookie = login(&app, "restricted@example.com", "pw").await;

    let mut ids = Vec::new();
    for name in ["node-a", "node-b"] {
        let created = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/v1/nodes")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"name":"{name}","hostname":"10.0.0.5","port":7171,"location":"rack-a"}}"#
                )))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
            .await
            .expect("a readable body");
        let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
        ids.push(node["id"].as_str().expect("an id").to_owned());
    }
    let mine: NodeId = ids[0].parse().expect("a node id");
    let other: NodeId = ids[1].parse().expect("a node id");

    // A restricted role granting node list and view on one node.
    let role = domain_access::Role::new(
        leaf_kernel::id::RoleId::new(),
        "node-operators".to_owned(),
        std::collections::BTreeSet::from([
            domain_access::Permission::NodeList,
            domain_access::Permission::NodeView,
            domain_access::Permission::NodeUpdate,
        ]),
        Some(std::collections::BTreeSet::from([mine])),
    )
    .expect("a valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign(restricted.id(), role.id())
        .await
        .expect("assigned");

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .header("cookie", &restricted_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["id"], ids[0]);

    let allowed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{mine}"))
            .header("cookie", &restricted_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);

    let refused = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{other}"))
            .header("cookie", &restricted_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);

    let deployable = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable")
            .header("cookie", &restricted_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(deployable.status(), StatusCode::OK);
    let body = axum::body::to_bytes(deployable.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["id"], ids[0]);

    let refused_bulk = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{other}/bulk-power"))
            .header("cookie", &restricted_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"start","servers":[]}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused_bulk.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn updating_a_node_records_changed_fields_in_activity() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let node_id = node["id"].as_str().expect("an id").to_owned();

    let updated = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"memory_total_mb":2048}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);

    let page = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminNodeUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].actor().user_id(), Some(admin.id()));
    assert!(
        records[0]
            .changes()
            .iter()
            .any(|change| change.field() == "memory_total_mb")
    );
    assert!(
        records[0]
            .changes()
            .iter()
            .all(|change| change.field() != "name")
    );

    let unchanged = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"memory_total_mb":2048}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unchanged.status(), StatusCode::OK);
    let page = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminNodeUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let records = page.entries();
    assert_eq!(records.len(), 1);
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers capacity rejection, unlimited overallocation, and maintenance exclusion"
)]
#[tokio::test]
async fn deployable_nodes_respect_capacity_overallocation_and_maintenance() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let bytes = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("body");
    let node: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let node_id = node["id"].as_str().expect("id").to_owned();

    let patched = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"memory_total_mb":1024,"disk_total_gb":10,"cpu_cores":4,"memory_overallocate_percent":0,"cpu_overallocate_percent":0,"disk_overallocate_percent":0}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(patched.status(), StatusCode::OK);

    let too_big = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable?memory_mb=2048")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(too_big.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(too_big.into_body(), 64 * 1024)
        .await
        .expect("body");
    let nodes: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(nodes["data"].as_array().expect("a page").len(), 0);

    let unlimited = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"memory_overallocate_percent":-1}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unlimited.status(), StatusCode::OK);
    let fits = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable?memory_mb=8192")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let bytes = axum::body::to_bytes(fits.into_body(), 64 * 1024)
        .await
        .expect("body");
    let nodes: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(nodes["data"].as_array().expect("a page").len(), 1);

    let maintenance = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"status":"maintenance"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(maintenance.status(), StatusCode::OK);
    let excluded = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable?memory_mb=512")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let bytes = axum::body::to_bytes(excluded.into_body(), 64 * 1024)
        .await
        .expect("body");
    let nodes: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(nodes["data"].as_array().expect("a page").len(), 0);
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers ranges, duplicates, invalid input, and bound deletion"
)]
#[tokio::test]
async fn bulk_allocations_create_ranges_skip_duplicates_and_refuse_bound_deletes() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let bytes = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("body");
    let node: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let node_id = node["id"].as_str().expect("id").to_owned();
    let node_uuid: NodeId = node_id.parse().expect("uuid");

    let bulk = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"address":"203.0.113.10:27015-27017","alias":"game","locked":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bulk.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(bulk.into_body(), 64 * 1024)
        .await
        .expect("body");
    let allocations: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(allocations.len(), 3);
    assert_eq!(allocations[0]["alias"], "game");
    assert_eq!(allocations[0]["locked"], true);
    let first_id: leaf_kernel::id::AllocationId = allocations[0]["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("uuid");

    let duplicate = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"address":"203.0.113.10:27016-27018"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(duplicate.into_body(), 64 * 1024)
        .await
        .expect("body");
    let created: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(created.len(), 1);

    for invalid in [
        r#"{"address":"203.0.113.10:80"}"#,
        r#"{"address":"203.0.113.10:1024-2024"}"#,
        r#"{"address":"203.0.113.0/24"}"#,
    ] {
        let response = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(invalid))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let server = domain_servers::Server::new(
        leaf_kernel::id::ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        node_uuid,
        "bound".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("spec"),
    )
    .expect("server");
    harness.servers.create(&server).await.expect("stored");
    harness
        .servers
        .bind_allocation(first_id, server.id())
        .await
        .expect("bound");
    let refused = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/allocations/{first_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
}

async fn post_bulk(app: &Router, cookie: &str, node_id: &str, body: serde_json::Value) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/allocations/bulk"))
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await
}

#[tokio::test]
async fn bulk_allocations_expand_port_entries_and_counts() {
    let known = NodeId::new();
    let (_, app, cookie) = admin_with_registered_node(known).await;

    let response = post_bulk(
        &app,
        &cookie,
        &known.to_string(),
        serde_json::json!({
            "address": "203.0.113.10",
            "ports": ["25565", "25570+5", "27015-27017"],
            "alias": "game",
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let created: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("json");
    let mut ports: Vec<u64> = created
        .iter()
        .map(|allocation| allocation["port"].as_u64().expect("port"))
        .collect();
    ports.sort_unstable();
    assert_eq!(
        ports,
        vec![
            25565, 25570, 25571, 25572, 25573, 25574, 25575, 27015, 27016, 27017
        ]
    );
    assert!(
        created
            .iter()
            .all(|allocation| allocation["alias"] == "game")
    );

    let overlapping = post_bulk(
        &app,
        &cookie,
        &known.to_string(),
        serde_json::json!({
            "address": "203.0.113.11",
            "ports": ["25565+2", "25566"],
        }),
    )
    .await;
    assert_eq!(overlapping.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(overlapping.into_body(), 64 * 1024)
        .await
        .expect("body");
    let created: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(created.len(), 3);

    for invalid in [
        serde_json::json!({"address": "203.0.113.10", "ports": []}),
        serde_json::json!({"address": "203.0.113.10", "ports": ["25565+1000"]}),
        serde_json::json!({"address": "203.0.113.10", "ports": ["65535+1"]}),
        serde_json::json!({"address": "203.0.113.10", "ports": ["80"]}),
        serde_json::json!({"address": "203.0.113.10", "port": 25565, "ports": ["25565"]}),
    ] {
        let response = post_bulk(&app, &cookie, &known.to_string(), invalid).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

async fn admin_cookie(harness: &Harness) -> (Router, String) {
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    (app, cookie)
}

async fn node_json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    serde_json::from_slice(&bytes).expect("a node document")
}

#[tokio::test]
async fn node_connection_and_service_fields_round_trip_through_the_api() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "name": "node-a",
                    "hostname": "node.example.com",
                    "port": 7171,
                    "location": "rack-a",
                    "scheme": "http",
                    "behind_proxy": true,
                    "daemon_connect_port": 9443,
                    "daemon_sftp_port": 2222,
                    "sftp_alias": "play.example.com",
                    "base_directory": "/srv/leaf",
                    "upload_size_bytes": 1_048_576,
                    "public": true,
                    "description": "EU node",
                    "tags": ["web", "eu", "web"],
                })
                .to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let node = node_json(created).await;
    let node_id = node["id"].as_str().expect("an id").to_owned();
    assert_eq!(node["hostname"], "node.example.com");
    assert_eq!(node["scheme"], "http");
    assert_eq!(node["behind_proxy"], true);
    assert_eq!(node["daemon_listen_port"], 9443);
    assert_eq!(node["daemon_connect_port"], 9443);
    assert_eq!(node["daemon_sftp_port"], 2222);
    assert_eq!(node["sftp_alias"], "play.example.com");
    assert_eq!(node["base_directory"], "/srv/leaf");
    assert_eq!(node["upload_size_bytes"], 1_048_576);
    assert_eq!(node["public"], true);
    assert_eq!(node["description"], "EU node");
    assert_eq!(node["tags"], serde_json::json!(["eu", "web"]));

    let updated = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "scheme": "https",
                    "daemon_connect_port": 9555,
                    "upload_size_bytes": 2048,
                    "public": false,
                    "description": "",
                    "tags": ["eu"],
                })
                .to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let node = node_json(updated).await;
    assert_eq!(node["scheme"], "https");
    assert_eq!(node["daemon_listen_port"], 9555);
    assert_eq!(node["daemon_connect_port"], 9555);
    assert_eq!(node["upload_size_bytes"], 2048);
    assert_eq!(node["public"], false);
    assert_eq!(node["description"], serde_json::Value::Null);
    assert_eq!(node["tags"], serde_json::json!(["eu"]));

    for invalid in [
        serde_json::json!({"scheme": "ftp"}),
        serde_json::json!({"base_directory": "relative/path"}),
        serde_json::json!({"tags": [" "]}),
        serde_json::json!({"daemon_listen_port": 7000}),
        serde_json::json!({"daemon_sftp_port": 0}),
    ] {
        let response = send(
            &app,
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/nodes/{node_id}"))
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(invalid.to_string()))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}"
        );
    }
}

#[tokio::test]
async fn registering_a_loopback_node_is_rejected_with_422() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;

    for address in ["localhost", "127.0.0.1", "::1"] {
        let response = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/v1/nodes")
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "name": "node-a",
                        "hostname": address,
                        "port": 7171,
                        "location": "rack-a",
                    })
                    .to_string(),
                ))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{address}"
        );
    }
}

#[tokio::test]
async fn deployable_nodes_filter_by_public_flag_and_tags() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;

    for (name, public, tags) in [
        ("node-a", true, vec!["eu", "web"]),
        ("node-b", true, vec!["eu"]),
        ("node-c", false, vec!["eu", "web"]),
    ] {
        let created = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/v1/nodes")
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "name": name,
                        "hostname": format!("{name}.example.com"),
                        "port": 7171,
                        "location": "rack-a",
                        "public": public,
                        "tags": tags,
                    })
                    .to_string(),
                ))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }

    let tagged = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable?tags=eu,web&name=node-a&per_page=1&sort=name")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(tagged.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(tagged.into_body(), 64 * 1024)
        .await
        .expect("body");
    let nodes: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(nodes["data"].as_array().expect("a page").len(), 1);
    assert_eq!(nodes["data"][0]["name"], "node-a");
    assert_eq!(nodes["meta"]["total"], 1);

    let all = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes/deployable?per_page=1&sort=name&direction=desc")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(all.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(all.into_body(), 64 * 1024)
        .await
        .expect("body");
    let nodes: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(nodes["data"].as_array().expect("a page").len(), 1);
    assert_eq!(nodes["meta"]["per_page"], 1);
    assert_eq!(
        nodes["meta"]["total"], 2,
        "private nodes are not deployable"
    );
}

#[tokio::test]
async fn configuration_document_contains_address_ports_and_base_directory() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a","base_directory":"/srv/leaf","daemon_sftp_port":2222}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/configuration"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let document = node_json(response).await;
    assert_eq!(document["hostname"], "10.0.0.5");
    assert_eq!(document["port"], 7171);
    assert_eq!(document["daemon_listen_port"], 8080);
    assert_eq!(document["daemon_connect_port"], 8080);
    assert_eq!(document["daemon_sftp_port"], 2222);
    assert_eq!(document["base_directory"], "/srv/leaf");
    assert_eq!(document["panel_url"], "https://panel.example.com");
    assert!(
        document["credential"]
            .as_str()
            .expect("a credential")
            .starts_with("leafnode_read_")
    );
}

#[tokio::test]
async fn configuration_redacts_credentials_without_update_permission() {
    let harness = Harness::new(NodeId::new());
    let (app, admin) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &admin)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let viewer = harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    harness
        .grant(viewer.id(), domain_access::Permission::NodeView)
        .await;
    let viewer_cookie = login(&app, "viewer@example.com", "pw").await;

    let full = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/configuration"))
            .header("cookie", &admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let full = node_json(full).await;
    let credential = full["credential"].as_str().expect("a credential");

    let redacted = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/configuration"))
            .header("cookie", &viewer_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(redacted.status(), StatusCode::OK);
    let redacted = node_json(redacted).await;
    assert_eq!(redacted["credential"], "[redacted]");
    assert_ne!(redacted["credential"], credential);
    assert_eq!(redacted["credential_scope"], "node-read");
}

#[tokio::test]
async fn deployment_command_includes_panel_url_node_id_and_node_read_credential() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/deployment"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let deployment = node_json(response).await;
    let command = deployment["command"].as_str().expect("a command");
    let credential = deployment["credential"].as_str().expect("a credential");
    assert!(command.contains("https://panel.example.com"), "{command}");
    assert!(command.contains(&node_id), "{command}");
    assert!(command.contains(credential), "{command}");
    assert!(command.contains("node-read"), "{command}");
    assert!(credential.starts_with("leafnode_read_"));
    assert_eq!(deployment["credential_scope"], "node-read");
    assert!(
        deployment["enrollment_token"]
            .as_str()
            .expect("a token")
            .starts_with("leafenroll_")
    );
}

#[tokio::test]
async fn rotating_the_credential_invalidates_the_previous_one() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let configuration = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/configuration"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let old = node_json(configuration).await["credential"]
        .as_str()
        .expect("a credential")
        .to_owned();

    let accepted = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/node-agent/nodes/{node_id}/configuration"))
            .header("authorization", format!("Bearer {old}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);

    let rotated = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/rotate-credential"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rotated.status(), StatusCode::OK);
    let rotated = node_json(rotated).await;
    let new = rotated["credential"].as_str().expect("a credential");
    assert_ne!(new, old);
    assert_eq!(rotated["scope"], "node-read");

    let rejected = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/node-agent/nodes/{node_id}/configuration"))
            .header("authorization", format!("Bearer {old}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);

    let accepted = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/node-agent/nodes/{node_id}/configuration"))
            .header("authorization", format!("Bearer {new}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
}

#[tokio::test]
async fn node_reset_report_is_authenticated_by_the_node_credential_and_queues_recovery() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let configuration = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}/configuration"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let credential = node_json(configuration).await["credential"]
        .as_str()
        .expect("a credential")
        .to_owned();

    let anonymous = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/node-agent/nodes/{node_id}/reset"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let reported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/node-agent/nodes/{node_id}/reset"))
            .header("authorization", format!("Bearer {credential}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(reported.status(), StatusCode::NO_CONTENT);
    let node: NodeId = node_id.parse().expect("uuid");
    assert!(
        harness.jobs.enqueued().iter().any(
            |job| matches!(job, domain_servers::job::Job::NodeReset { node_id } if *node_id == node)
        ),
        "the reset recovery job is queued"
    );
}

#[tokio::test]
async fn enrollment_token_is_one_time_and_csr_is_signed() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let token_response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/enrollment-token"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(token_response.status(), StatusCode::OK);
    let token = node_json(token_response).await["token"]
        .as_str()
        .expect("a token")
        .to_owned();

    let bad_csr = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/enroll"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"token": token, "csr_pem": ""}).to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bad_csr.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let enrolled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/enroll"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "token": token,
                    "csr_pem": "-----BEGIN CERTIFICATE REQUEST-----\nfake\n-----END CERTIFICATE REQUEST-----"
                })
                .to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(enrolled.status(), StatusCode::OK);
    let enrolled = node_json(enrolled).await;
    assert!(
        enrolled["certificate_pem"]
            .as_str()
            .expect("a certificate")
            .contains("node-a")
    );
    assert!(
        enrolled["ca_pem"]
            .as_str()
            .expect("the CA")
            .contains("fake-ca")
    );

    let reused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node_id}/enroll"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"token": token, "csr_pem": "another-csr"}).to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(reused.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn push_failure_still_saves_the_node_update() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let node_id = node_json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let updated = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"base_directory":"/srv/updated"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = node_json(updated).await;
    assert_eq!(updated["base_directory"], "/srv/updated");
    assert_eq!(updated["push"]["pushed"], false);
    assert!(updated["push"]["error"].as_str().is_some());

    let saved = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(node_json(saved).await["base_directory"], "/srv/updated");
}
async fn admin_with_registered_node(known: NodeId) -> (Harness, Router, String) {
    let harness = Harness::new(known);
    let node = domain_nodes::Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Offline,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let (app, cookie) = admin_cookie(&harness).await;

    (harness, app, cookie)
}

#[tokio::test]
async fn node_overview_reports_version_system_utilization_and_addresses() {
    let known = NodeId::new();
    let (_, app, cookie) = admin_with_registered_node(known).await;

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{known}/overview"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = node_json(response).await;
    assert_eq!(body["version"], "fake-agent/0.1.0");
    assert_eq!(body["system_info"]["hostname"], "node.example.com");
    assert_eq!(body["system_info"]["os"], "Linux");
    assert_eq!(body["system_info"]["cpu_cores"], 4);
    assert_eq!(body["utilization"]["memory_used_mb"], 512);
    assert_eq!(body["utilization"]["memory_total_mb"], 4096);
    assert_eq!(body["utilization"]["disk_total_gb"], 100);
    assert_eq!(
        body["ip_addresses"],
        serde_json::json!(["10.0.0.5", "203.0.113.5"])
    );
}

#[tokio::test]
async fn unreachable_node_overview_reports_unreachable() {
    let known = NodeId::new();
    let (harness, app, cookie) = admin_with_registered_node(known).await;
    harness.gateway.set_unreachable("connection refused");

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{known}/overview"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .expect("a problem document"),
        "application/problem+json"
    );
    let body = node_json(response).await;
    assert_eq!(body["title"], "Node unreachable");
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("unreachable"),
        "{body}"
    );
}

#[tokio::test]
async fn node_diagnostics_are_redacted() {
    let known = NodeId::new();
    let (_, app, cookie) = admin_with_registered_node(known).await;

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{known}/diagnostics"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = node_json(response).await;
    let lines = body["log_lines"].as_array().expect("log lines");
    assert_eq!(lines.len(), 3);
    let joined = lines
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!joined.contains("hunter2"), "{joined}");
    assert!(!joined.contains("fake-token"), "{joined}");
    assert!(joined.contains("[redacted]"), "{joined}");
    assert_eq!(body["endpoints"]["grpc_bind"], "0.0.0.0:7171");
    assert_eq!(body["endpoints"]["signed_url_secret"], "[redacted]");
    assert!(
        !body.to_string().contains("super-secret"),
        "the endpoint secret is omitted"
    );
}

#[tokio::test]
async fn unreachable_node_diagnostics_report_unreachable() {
    let known = NodeId::new();
    let (harness, app, cookie) = admin_with_registered_node(known).await;
    harness.gateway.set_unreachable("connection refused");

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{known}/diagnostics"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = node_json(response).await;
    assert_eq!(body["title"], "Node unreachable");
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("unreachable"),
        "{body}"
    );
}

#[tokio::test]
async fn node_overview_and_diagnostics_require_node_view() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let node = domain_nodes::Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Offline,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let app = app(&harness);
    let cookie = login(&app, "plain@example.com", "pw").await;

    for path in ["overview", "diagnostics"] {
        let response = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes/{known}/{path}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn the_openapi_document_lists_the_node_overview_and_diagnostics_routes() {
    let document = http_nodes::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");

    assert!(paths.contains_key("/api/v1/nodes/{id}/overview"));
    assert!(paths.contains_key("/api/v1/nodes/{id}/diagnostics"));
}

#[tokio::test]
async fn an_action_performed_with_an_api_key_records_the_token_in_activity() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-a","hostname":"10.0.0.5","port":7171,"location":"rack-a"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    let node_id = node["id"].as_str().expect("an id").to_owned();

    let (key, secret) = harness
        .state
        .api_keys
        .as_ref()
        .expect("api keys enabled")
        .create(
            admin.id(),
            domain_api_keys::KeyOwner::User(admin.id()),
            "automation",
            std::collections::BTreeSet::from([domain_access::Permission::RootAdmin]),
            None,
            Vec::new(),
        )
        .await
        .expect("key created");

    let updated = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{node_id}"))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"memory_total_mb":2048}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);

    let page = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminNodeUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].actor().token_id(), Some(key.id()));
}

#[tokio::test]
async fn a_node_with_only_finished_transfer_batches_can_be_deleted() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let node = domain_nodes::Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let created = "2026-12-17T12:00:00Z".parse().expect("a valid instant");
    let finished = "2026-12-17T12:05:00Z".parse().expect("a valid instant");
    let batch = TransferBatch::restore(
        leaf_kernel::id::TransferBatchId::new(),
        NodeId::new(),
        node.id(),
        vec![BatchItem {
            server_id: ServerId::new(),
            status: BatchItemStatus::Successful,
            was_running: false,
            error: None,
            started_at: None,
            allocations: Vec::new(),
            backups: Vec::new(),
        }],
        BatchStatus::Completed,
        created,
        Some(finished),
    )
    .expect("a finished batch");
    harness
        .transfer_batches
        .create(&batch)
        .await
        .expect("stored");

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/nodes/{}", node.id()))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn node_view_reports_allocated_resources_and_software_versions() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let node = domain_nodes::Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let mut server = domain_servers::Server::new(
        ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        known,
        "mine".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.mark_running().expect("running");
    harness.servers.create(&server).await.expect("stored");
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{known}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let node: serde_json::Value = serde_json::from_slice(&body).expect("a node document");
    assert_eq!(node["allocated_cpu_cores"], 2);
    assert_eq!(node["allocated_memory_mb"], 1024);
    assert_eq!(node["allocated_disk_gb"], 10);
    assert_eq!(node["software_versions"]["agent"], "fake-agent/0.1.0");
}

#[tokio::test]
async fn dhcp_rebuild_reaches_the_node_and_requires_its_permission() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let node = domain_nodes::Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let app = app(&harness);
    let admin = login(&app, "admin@example.com", "pw").await;
    let plain = login(&app, "plain@example.com", "pw").await;

    let refused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{known}/dhcp/rebuild"))
            .header("cookie", &plain)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"network":"lan"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let rebuilt = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{known}/dhcp/rebuild"))
            .header("cookie", &admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"network":"lan"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rebuilt.status(), StatusCode::NO_CONTENT);
    assert!(
        harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "rebuild_dhcp lan"),
        "{:?}",
        harness.gateway.calls()
    );
}

async fn node_terminal_fixture() -> (Harness, Router, String, NodeId, ServerId) {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let node = domain_nodes::Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers")
        .id();
    let mut server = domain_servers::Server::new(
        ServerId::new(),
        domain_servers::ServerOwner::User(owner),
        known,
        "mine".to_owned(),
        domain_servers::ServerKind::Container,
        domain_servers::ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-1".to_owned()));
    server.mark_running().expect("running");
    harness.servers.create(&server).await.expect("stored");
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    (harness, app, cookie, known, server.id())
}

#[tokio::test]
async fn node_terminal_opens_a_recorded_session() {
    let (harness, app, cookie, node, server) = node_terminal_fixture().await;

    let opened = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{node}/terminal"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"server_id":"{server}"}}"#)))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(opened.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(opened.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let session: serde_json::Value = serde_json::from_slice(&body).expect("a session");
    assert_eq!(session["node_id"], node.to_string());
    assert_eq!(session["server_id"], server.to_string());
    assert!(
        session["websocket_path"]
            .as_str()
            .expect("a websocket path")
            .starts_with(&format!("/api/v1/nodes/{node}/terminal/ws"))
    );
    let page = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminNodeTerminalOpened),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let records = page.entries();
    assert_eq!(records.len(), 1);
    assert!(records[0].actor().user_id().is_some());
}

#[tokio::test]
async fn node_terminal_socket_runs_commands_and_logs_the_duration() {
    use futures::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    let (harness, app, cookie, node, server) = node_terminal_fixture().await;
    harness.gateway.set_exec_stdout("hello\n");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });

    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
            "ws://{address}/api/v1/nodes/{node}/terminal/ws?server={server}"
        ))
        .expect("a websocket request");
    request
        .headers_mut()
        .insert("cookie", cookie.parse().expect("a cookie header value"));
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("the terminal socket connects");
    socket
        .send(WsMessage::Text("echo hello".into()))
        .await
        .expect("the command is sent");
    let reply = socket.next().await.expect("a reply").expect("a frame");
    let text = reply.into_text().expect("a text frame");
    let payload: serde_json::Value = serde_json::from_str(text.as_str()).expect("json");
    assert_eq!(payload["type"], "output");
    assert_eq!(payload["output"], "hello\n");
    assert_eq!(payload["exit_code"], 0);
    assert!(
        harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "exec fake-1 sh -c echo hello"),
        "{:?}",
        harness.gateway.calls()
    );
    socket.close(None).await.expect("closes");
    drop(socket);
    let mut records = Vec::new();
    for _ in 0..50 {
        let page = domain_audit::AuditRepository::query(
            harness.audit.repository.as_ref(),
            &domain_audit::AuditQuery {
                event: Some(domain_audit::AuditEvent::AdminNodeTerminal),
                ..domain_audit::AuditQuery::default()
            },
            &domain_audit::AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("lists audit");
        records = page.entries().to_vec();
        if !records.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(records.len(), 1);
    assert!(records[0].actor().user_id().is_some());
    assert!(records[0].properties()["duration_ms"].is_u64());
    task.abort();
}

#[tokio::test]
async fn the_openapi_document_lists_the_node_terminal_and_dhcp_routes() {
    let document = http_nodes::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");

    assert!(paths.contains_key("/api/v1/nodes/{id}/terminal"));
    assert!(paths.contains_key("/api/v1/nodes/{id}/dhcp/rebuild"));
}

/// Register a node through the API and return its rendered document.
async fn registered_node(app: &Router, cookie: &str, body: serde_json::Value) -> serde_json::Value {
    let created = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/nodes")
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED, "{body}");
    node_json(created).await
}

/// Patch a node through the API and assert the change is accepted.
async fn patch_node(app: &Router, cookie: &str, id: &str, body: serde_json::Value) {
    let updated = send(
        app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK, "{body}");
}

/// The node names the list returns for a query string.
async fn listed_node_names(app: &Router, cookie: &str, query: &str) -> Vec<String> {
    let response = send(
        app,
        Request::builder()
            .uri(format!("/api/v1/nodes{query}"))
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "{query}");
    let page = node_json(response).await;
    page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|node| node["name"].as_str().expect("a name").to_owned())
        .collect()
}

#[tokio::test]
async fn the_node_list_filters_by_status_kind_tag_and_name() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    let alpha = registered_node(
        &app,
        &cookie,
        serde_json::json!({
            "name": "Alpha",
            "hostname": "10.0.0.1",
            "port": 7171,
            "location": "rack-a",
            "tags": ["eu", "ssd"],
        }),
    )
    .await;
    let beta = registered_node(
        &app,
        &cookie,
        serde_json::json!({
            "name": "beta",
            "hostname": "10.0.0.2",
            "port": 7171,
            "location": "rack-b",
            "tags": ["us"],
        }),
    )
    .await;
    let gamma = registered_node(
        &app,
        &cookie,
        serde_json::json!({
            "name": "gamma",
            "hostname": "10.0.0.3",
            "port": 7171,
            "location": "rack-a",
            "tags": ["eu"],
        }),
    )
    .await;

    patch_node(
        &app,
        &cookie,
        alpha["id"].as_str().expect("an id"),
        serde_json::json!({"status": "online", "kinds": ["vm"]}),
    )
    .await;
    patch_node(
        &app,
        &cookie,
        beta["id"].as_str().expect("an id"),
        serde_json::json!({"status": "maintenance", "kinds": ["container"]}),
    )
    .await;
    patch_node(
        &app,
        &cookie,
        gamma["id"].as_str().expect("an id"),
        serde_json::json!({"status": "online", "kinds": ["vm", "container"]}),
    )
    .await;

    // Online status is derived from liveness, so a node reads online only
    // while its last report is inside the window.
    for id in [
        alpha["id"].as_str().expect("an id"),
        gamma["id"].as_str().expect("an id"),
    ] {
        let id: NodeId = id.parse().expect("a node id");
        let mut node = harness
            .nodes
            .find_by_id(id)
            .await
            .expect("the lookup works")
            .expect("the node exists");
        node.set_last_seen(Some(harness.clock.now()));
        harness.nodes.update(&node).await.expect("the update works");
    }

    assert_eq!(
        listed_node_names(&app, &cookie, "?status=maintenance").await,
        ["beta"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?status=online").await,
        ["Alpha", "gamma"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?kind=container").await,
        ["beta", "gamma"]
    );
    assert_eq!(listed_node_names(&app, &cookie, "?tag=us").await, ["beta"]);
    assert_eq!(
        listed_node_names(&app, &cookie, "?name=alp").await,
        ["Alpha"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?status=online&kind=vm&tag=eu&name=gam").await,
        ["gamma"]
    );
}

#[tokio::test]
async fn the_node_list_sorts_by_key_and_direction_and_keeps_pagination() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;
    for (index, (name, location)) in [
        ("charlie", "rack-b"),
        ("alpha", "rack-c"),
        ("bravo", "rack-a"),
    ]
    .into_iter()
    .enumerate()
    {
        registered_node(
            &app,
            &cookie,
            serde_json::json!({
                "name": name,
                "hostname": format!("10.0.0.{}", index + 1),
                "port": 7171,
                "location": location,
            }),
        )
        .await;
    }

    assert_eq!(
        listed_node_names(&app, &cookie, "?sort=name").await,
        ["alpha", "bravo", "charlie"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?sort=name&direction=desc").await,
        ["charlie", "bravo", "alpha"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?sort=location").await,
        ["bravo", "charlie", "alpha"]
    );
    assert_eq!(
        listed_node_names(&app, &cookie, "?sort=location&direction=desc").await,
        ["alpha", "charlie", "bravo"]
    );

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes?sort=name&page=2&per_page=1")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert_eq!(status, StatusCode::OK, "{text}");
    let page: serde_json::Value = serde_json::from_str(&text).expect("a page document");
    assert_eq!(page["meta"]["total"], 3);
    assert_eq!(page["meta"]["page"], 2);
    assert_eq!(page["meta"]["per_page"], 1);
    assert_eq!(page["data"][0]["name"], "bravo");
}

#[tokio::test]
async fn malformed_node_list_filters_and_sorts_are_rejected_with_422() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie) = admin_cookie(&harness).await;

    for query in [
        "?status=rebooting",
        "?sort=hostname",
        "?direction=sideways",
        "?sort=name&direction=up",
    ] {
        let response = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes{query}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
    }
}

#[tokio::test]
async fn the_openapi_document_declares_the_node_list_filters_and_sort() {
    let document = http_nodes::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let parameters = document["paths"]["/api/v1/nodes"]["get"]["parameters"]
        .as_array()
        .expect("parameters");
    let names: Vec<&str> = parameters
        .iter()
        .filter_map(|parameter| parameter["name"].as_str())
        .collect();

    for expected in [
        "status",
        "kind",
        "tag",
        "name",
        "sort",
        "direction",
        "page",
        "per_page",
    ] {
        assert!(
            names.contains(&expected),
            "{expected} missing from {names:?}"
        );
    }
}

fn observed_snapshot(harness: &Harness) -> NodeObservedState {
    let observed_at = harness.clock.now();
    let capabilities = NodeCapabilities::from_entries(BTreeMap::from([
        (
            (CapabilityScope::Node, CapabilityOperation::SystemInfo),
            CapabilityState::Ready,
        ),
        (
            (CapabilityScope::Node, CapabilityOperation::Firewall),
            CapabilityState::unavailable("nft is absent").expect("a reason"),
        ),
        (
            (
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::InstanceCreate,
            ),
            CapabilityState::Unsupported,
        ),
    ]))
    .expect("a valid snapshot");

    NodeObservedState::new(
        "boot-7",
        12,
        observed_at,
        NodeHealth::Degraded {
            reason: "one provider is unavailable".to_owned(),
        },
        BTreeMap::from([("agent".to_owned(), "0.2.0".to_owned())]),
        capabilities,
        vec![
            ObservedDataRoot::new("volumes", true, true, 1_000_000, 400_000, None)
                .expect("a valid root"),
            ObservedDataRoot::new(
                "backups",
                false,
                false,
                2_000_000,
                0,
                Some("mount is missing".to_owned()),
            )
            .expect("a valid root"),
        ],
        FirewallEnforcement::unavailable("nft is absent").expect("a reason"),
        Some(
            ObservedAppliedConfig::new(
                3,
                "digest-3",
                AppliedConfigStatus::Degraded {
                    reason: "network degraded".to_owned(),
                },
            )
            .expect("an applied config"),
        ),
        vec![
            ObservedInstance::new(
                "vm-1",
                InstanceKind::Vm,
                ObservedLifecycle::Creating,
                observed_at,
            )
            .expect("an instance")
            .with_operation("op-1", Some(40), Some("pulling image"))
            .expect("an operation"),
            ObservedInstance::new(
                "ct-1",
                InstanceKind::Container,
                ObservedLifecycle::Running,
                observed_at,
            )
            .expect("an instance"),
        ],
    )
    .expect("a valid snapshot")
}

fn desired_config_draft() -> DesiredConfigDraft {
    DesiredConfigDraft::new(
        vec![
            DataRoot::new(
                "volumes",
                "/srv/volumes",
                vec![DataRootPurpose::Volumes],
                None,
            )
            .expect("a valid root"),
        ],
        vec![PoolSpec::new("default", "volumes", "dir").expect("a valid pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("an address")),
            )
            .expect("a valid network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true))
            .expect("a valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid upnp settings")),
    )
    .expect("a valid draft")
}

async fn seed_revision(
    harness: &Harness,
    node: NodeId,
    number: u64,
    status: RevisionApplyStatus,
    applied_revision: Option<u64>,
    last_error: Option<String>,
) -> NodeConfigRevision {
    let at = harness.clock.now();
    let revision = NodeConfigRevision::pending(node, desired_config_draft().document(number), at);
    harness
        .config_revisions
        .save_revision(&revision)
        .await
        .expect("saved");
    harness
        .config_revisions
        .record_apply_status(node, number, status, applied_revision, last_error, at)
        .await
        .expect("recorded")
}

async fn observed_node(harness: &Harness) -> (Router, String, NodeId) {
    let (app, cookie) = admin_cookie(harness).await;
    let created = registered_node(
        &app,
        &cookie,
        serde_json::json!({
            "name": "node-a",
            "hostname": "10.0.0.5",
            "port": 7171,
            "location": "rack-a",
        }),
    )
    .await;
    let id: NodeId = created["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a node id");

    (app, cookie, id)
}

#[tokio::test]
async fn observed_state_route_reports_snapshot_age_health_capabilities_roots_config_and_instances()
{
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;
    let observed_at = harness.clock.now();
    harness
        .state
        .nodes
        .record_observed_state(id, observed_snapshot(&harness))
        .await
        .expect("records");
    harness.fixed_clock.advance(45);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}/observed-state"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = node_json(response).await;
    let state = &body["observed_state"];
    assert_eq!(state["boot_id"], "boot-7");
    assert_eq!(state["revision"], 12);
    assert_eq!(state["observed_at"], observed_at.to_string());
    assert_eq!(state["age_seconds"], 45);
    assert_eq!(state["stale"], false);
    assert_eq!(state["health"]["state"], "degraded");
    assert_eq!(state["health"]["reason"], "one provider is unavailable");
    assert_eq!(state["software_versions"]["agent"], "0.2.0");

    let capabilities = state["capabilities"].as_array().expect("capabilities");
    assert_eq!(capabilities.len(), 3);
    let ready = capabilities
        .iter()
        .find(|capability| capability["operation"] == "system_info")
        .expect("the ready capability");
    assert_eq!(ready["scope"], "node");
    assert_eq!(ready["state"], "ready");
    assert!(ready.get("reason").is_none(), "{ready}");
    let unavailable = capabilities
        .iter()
        .find(|capability| capability["operation"] == "firewall")
        .expect("the unavailable capability");
    assert_eq!(unavailable["state"], "unavailable");
    assert_eq!(unavailable["reason"], "nft is absent");
    let unsupported = capabilities
        .iter()
        .find(|capability| capability["operation"] == "instance_create")
        .expect("the unsupported capability");
    assert_eq!(unsupported["scope"], "vm");
    assert_eq!(unsupported["state"], "unsupported");

    let roots = state["data_roots"].as_array().expect("data roots");
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0]["name"], "volumes");
    assert_eq!(roots[0]["available"], true);
    assert_eq!(roots[0]["writable"], true);
    assert_eq!(roots[0]["capacity_bytes"], 1_000_000);
    assert_eq!(roots[0]["free_bytes"], 400_000);
    assert!(roots[0].get("reason").is_none(), "{}", roots[0]);
    assert_eq!(roots[1]["name"], "backups");
    assert_eq!(roots[1]["available"], false);
    assert_eq!(roots[1]["writable"], false);
    assert_eq!(roots[1]["reason"], "mount is missing");

    assert_eq!(state["firewall"]["state"], "unavailable");
    assert_eq!(state["firewall"]["reason"], "nft is absent");
    let applied = &state["applied_config"];
    assert_eq!(applied["revision"], 3);
    assert_eq!(applied["digest"], "digest-3");
    assert_eq!(applied["status"], "degraded");
    assert_eq!(applied["reason"], "network degraded");

    let instances = state["instances"].as_array().expect("instances");
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0]["provider_id"], "vm-1");
    assert_eq!(instances[0]["kind"], "vm");
    assert_eq!(instances[0]["lifecycle"], "creating");
    assert_eq!(instances[0]["operation_id"], "op-1");
    assert_eq!(instances[0]["progress"], 40);
    assert_eq!(instances[0]["step"], "pulling image");
    assert_eq!(instances[0]["updated_at"], observed_at.to_string());
    assert_eq!(instances[1]["provider_id"], "ct-1");
    assert_eq!(instances[1]["kind"], "container");
    assert_eq!(instances[1]["lifecycle"], "running");
    assert!(instances[1]["operation_id"].is_null());
    assert!(instances[1]["progress"].is_null());
    assert!(instances[1]["step"].is_null());
}

#[tokio::test]
async fn observed_state_route_returns_null_before_the_first_report() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}/observed-state"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = node_json(response).await;
    assert_eq!(body, serde_json::json!({ "observed_state": null }));
}

#[tokio::test]
async fn stale_observation_shows_age_and_reports_the_node_offline() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;
    let observed_at = harness.clock.now();
    harness
        .state
        .nodes
        .record_observed_state(id, observed_snapshot(&harness))
        .await
        .expect("records");
    let elapsed = app_nodes::LIVENESS_WINDOW_SECONDS + 1;
    harness.fixed_clock.advance(elapsed);
    let age = u64::try_from(elapsed).expect("a positive age");

    let node_response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(node_response.status(), StatusCode::OK);
    let node = node_json(node_response).await;
    assert_eq!(node["status"], "offline");
    assert_eq!(node["observed_at"], observed_at.to_string());
    assert_eq!(node["age_seconds"], age);
    assert_eq!(node["stale"], true);

    let state_response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}/observed-state"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(state_response.status(), StatusCode::OK);
    let body = node_json(state_response).await;
    assert_eq!(body["observed_state"]["age_seconds"], age);
    assert_eq!(body["observed_state"]["stale"], true);

    let patched = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"status":"maintenance"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(patched.status(), StatusCode::OK);
    let maintained = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(node_json(maintained).await["status"], "maintenance");
}

#[tokio::test]
async fn node_view_includes_observation_age_capability_readiness_and_config_summary() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;
    let observed_at = harness.clock.now();
    harness
        .state
        .nodes
        .record_observed_state(id, observed_snapshot(&harness))
        .await
        .expect("records");
    harness.fixed_clock.advance(10);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let node = node_json(response).await;
    assert_eq!(node["status"], "online");
    assert_eq!(node["observed_at"], observed_at.to_string());
    assert_eq!(node["age_seconds"], 10);
    assert_eq!(node["stale"], false);
    let capabilities = node["capabilities"].as_array().expect("capabilities");
    assert_eq!(capabilities.len(), 3);
    let firewall = capabilities
        .iter()
        .find(|capability| capability["operation"] == "firewall")
        .expect("the unavailable capability");
    assert_eq!(firewall["state"], "unavailable");
    assert_eq!(firewall["reason"], "nft is absent");
    assert!(node["config"].is_null(), "{node}");

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/nodes")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = node_json(listed).await;
    let first = &page["data"][0];
    assert_eq!(first["observed_at"], observed_at.to_string());
    assert_eq!(first["age_seconds"], 10);
    assert_eq!(first["stale"], false);
    assert_eq!(
        first["capabilities"]
            .as_array()
            .expect("capabilities")
            .len(),
        3
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario seeds every apply status and asserts the full revision history"
)]
#[tokio::test]
async fn config_status_route_reports_every_apply_state_and_the_revision_list() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;
    let first = seed_revision(&harness, id, 1, RevisionApplyStatus::Applied, Some(1), None).await;
    harness.fixed_clock.advance(60);
    let second = seed_revision(
        &harness,
        id,
        2,
        RevisionApplyStatus::Degraded {
            reason: "rollback failed on network".to_owned(),
        },
        Some(1),
        Some("rollback failed on network".to_owned()),
    )
    .await;
    harness.fixed_clock.advance(60);
    let third = seed_revision(
        &harness,
        id,
        3,
        RevisionApplyStatus::RestartRequired {
            reason: "pools[0].driver requires a restart".to_owned(),
        },
        None,
        Some("pools[0].driver requires a restart".to_owned()),
    )
    .await;
    harness.fixed_clock.advance(60);
    let fourth = seed_revision(
        &harness,
        id,
        4,
        RevisionApplyStatus::Failed {
            reason: "stale revision 4 rejected".to_owned(),
        },
        Some(1),
        Some("stale revision 4 rejected".to_owned()),
    )
    .await;
    harness.fixed_clock.advance(60);
    let fifth = seed_revision(
        &harness,
        id,
        5,
        RevisionApplyStatus::Pending,
        None,
        Some("agent unreachable".to_owned()),
    )
    .await;

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}/config-status"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let status = node_json(response).await;
    assert_eq!(status["latest_revision"], 5);
    assert_eq!(status["latest_digest"], fifth.digest());
    assert_eq!(status["status"], "pending");
    assert!(status["reason"].is_null(), "{status}");
    assert_eq!(status["applied_revision"], 1);
    assert_eq!(status["last_error"], "agent unreachable");

    let revisions = status["revisions"].as_array().expect("revisions");
    assert_eq!(revisions.len(), 5);
    for (index, (revision, expected_status, expected_reason, expected_applied)) in [
        (&first, "applied", None, Some(1)),
        (
            &second,
            "degraded",
            Some("rollback failed on network"),
            Some(1),
        ),
        (
            &third,
            "restart_required",
            Some("pools[0].driver requires a restart"),
            None,
        ),
        (
            &fourth,
            "failed",
            Some("stale revision 4 rejected"),
            Some(1),
        ),
        (&fifth, "pending", None, None),
    ]
    .into_iter()
    .enumerate()
    {
        let item = &revisions[index];
        assert_eq!(item["revision"], revision.revision());
        assert_eq!(item["digest"], revision.digest());
        assert_eq!(item["status"], expected_status);
        match expected_reason {
            Some(reason) => assert_eq!(item["reason"], reason),
            None => assert!(item["reason"].is_null(), "{item}"),
        }
        assert_eq!(item["created_at"], revision.created_at().to_string());
        match expected_applied {
            Some(applied) => assert_eq!(item["applied_revision"], applied),
            None => assert!(item["applied_revision"].is_null(), "{item}"),
        }
    }

    let node_response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/nodes/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let node = node_json(node_response).await;
    assert_eq!(node["config"]["latest_revision"], 5);
    assert_eq!(node["config"]["applied_revision"], 1);
    assert_eq!(node["config"]["apply_status"], "pending");
    assert!(node["config"]["reason"].is_null(), "{node}");
}

#[tokio::test]
async fn observed_state_and_config_status_require_node_view_and_a_session() {
    let harness = Harness::new(NodeId::new());
    let (app, cookie, id) = observed_node(&harness).await;
    harness
        .state
        .nodes
        .record_observed_state(id, observed_snapshot(&harness))
        .await
        .expect("records");
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let plain = login(&app, "plain@example.com", "pw").await;
    let restricted = harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    let role = domain_access::Role::new(
        leaf_kernel::id::RoleId::new(),
        "node-viewers".to_owned(),
        std::collections::BTreeSet::from([domain_access::Permission::NodeView]),
        Some(std::collections::BTreeSet::from([NodeId::new()])),
    )
    .expect("a valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign(restricted.id(), role.id())
        .await
        .expect("assigned");
    let restricted_cookie = login(&app, "restricted@example.com", "pw").await;

    for path in ["observed-state", "config-status"] {
        let refused = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes/{id}/{path}"))
                .header("cookie", &plain)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{path}");

        let anonymous = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes/{id}/{path}"))
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED, "{path}");

        let invisible = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes/{id}/{path}"))
                .header("cookie", &restricted_cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(invisible.status(), StatusCode::NOT_FOUND, "{path}");

        let allowed = send(
            &app,
            Request::builder()
                .uri(format!("/api/v1/nodes/{id}/{path}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(allowed.status(), StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn the_openapi_document_lists_the_observed_state_and_config_status_routes() {
    let document = http_nodes::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");

    assert!(paths.contains_key("/api/v1/nodes/{id}/observed-state"));
    assert!(paths.contains_key("/api/v1/nodes/{id}/config-status"));
}
