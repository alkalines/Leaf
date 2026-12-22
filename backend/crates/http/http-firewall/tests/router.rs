//! Router tests for firewall plans, server firewalls, and node firewall
//! status.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_firewall::FirewallPlanId;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_firewall::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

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

async fn call(
    app: &Router,
    method: &str,
    cookie: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

fn rule(action: &str, ports: &str) -> serde_json::Value {
    serde_json::json!({
        "action": action,
        "protocol": "tcp",
        "source": "0.0.0.0/0",
        "destination": "0.0.0.0/0",
        "ports": ports
    })
}

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the plan scenario covers creation, validation, rule replacement, and deletion"
)]
async fn plans_validate_rules_and_refuse_duplicate_names() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "web",
            "scope": "admin",
            "rules": [rule("allow", "80"), rule("allow", "443")]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let plan = json(created).await;
    assert_eq!(plan["name"], "web");
    assert_eq!(plan["scope"], "admin");
    assert!(plan["owner_id"].is_null());
    assert_eq!(plan["rules"].as_array().expect("rules").len(), 2);
    let id = plan["id"].as_str().expect("an id");

    let duplicate = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "web",
            "scope": "admin",
            "rules": [rule("allow", "80")]
        })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let empty = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "empty",
            "scope": "admin",
            "rules": []
        })),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_action = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "bad",
            "scope": "admin",
            "rules": [rule("reject", "80")]
        })),
    )
    .await;
    assert_eq!(bad_action.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_ports = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "bad",
            "scope": "admin",
            "rules": [rule("allow", "443-80")]
        })),
    )
    .await;
    assert_eq!(bad_ports.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_scope = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "bad",
            "scope": "global",
            "rules": [rule("allow", "80")]
        })),
    )
    .await;
    assert_eq!(bad_scope.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "admin-plan",
            "scope": "admin",
            "rules": [rule("allow", "80")]
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let own = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/firewall/plans",
        Some(serde_json::json!({
            "name": "mine",
            "scope": "end_user",
            "rules": [rule("deny", "25")]
        })),
    )
    .await;
    assert_eq!(own.status(), StatusCode::CREATED);
    let own = json(own).await;
    assert_eq!(own["owner_id"], fixture.owner_id.to_string());

    let listed =
        json(call(&app, "GET", &fixture.owner, "/api/v1/firewall/plans", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 2);

    let replaced = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{id}/rules"),
        Some(serde_json::json!({ "rules": [rule("allow", "8080-8090")] })),
    )
    .await;
    assert_eq!(replaced.status(), StatusCode::OK);
    let replaced = json(replaced).await;
    assert_eq!(replaced["rules"][0]["ports"], "8080-8090");

    let empty_rules = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{id}/rules"),
        Some(serde_json::json!({ "rules": [] })),
    )
    .await;
    assert_eq!(empty_rules.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{}/rules", FirewallPlanId::new()),
        Some(serde_json::json!({ "rules": [rule("allow", "80")] })),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the apply scenario covers plan application, bulk apply, direct rules, and clearing"
)]
async fn applying_a_plan_pushes_to_the_node_and_blocks_deletion() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let plan = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/firewall/plans",
            Some(serde_json::json!({
                "name": "web",
                "scope": "admin",
                "rules": [rule("allow", "80")]
            })),
        )
        .await,
    )
    .await;
    let plan_id = plan["id"].as_str().expect("an id");

    let record = server(fixture.owner_id, fixture.node, "web");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let applied = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{plan_id}/apply"),
        Some(serde_json::json!({ "server_id": server_id })),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied = json(applied).await;
    assert_eq!(applied["plan_id"], plan_id);
    assert_eq!(applied["rules"][0]["ports"], "80");

    let current = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/firewall"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(current["plan_id"], plan_id);

    let blocked = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{plan_id}"),
        None,
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);

    let bulk = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{plan_id}/bulk-apply"),
        Some(serde_json::json!({
            "servers": [server_id, leaf_kernel::id::ServerId::new().to_string()]
        })),
    )
    .await;
    assert_eq!(bulk.status(), StatusCode::OK);
    let bulk = json(bulk).await;
    assert_eq!(bulk["applied"].as_array().expect("applied").len(), 1);
    assert_eq!(bulk["failures"].as_array().expect("failures").len(), 1);

    let refused_bulk = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/firewall/plans/{plan_id}/bulk-apply"),
        Some(serde_json::json!({ "servers": [server_id] })),
    )
    .await;
    assert_eq!(refused_bulk.status(), StatusCode::FORBIDDEN);

    let direct = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/firewall/rules"),
        Some(serde_json::json!({ "rules": [rule("deny", "22")] })),
    )
    .await;
    assert_eq!(direct.status(), StatusCode::OK);
    assert_eq!(json(direct).await["rules"][0]["action"], "deny");

    let refused_direct = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/firewall/rules"),
        Some(serde_json::json!({ "rules": [rule("deny", "22")] })),
    )
    .await;
    assert_eq!(refused_direct.status(), StatusCode::FORBIDDEN);

    let cleared = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/firewall"),
        None,
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::NO_CONTENT);

    let after = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/firewall"),
            None,
        )
        .await,
    )
    .await;
    assert!(after["plan_id"].is_null());
    assert_eq!(after["rules"].as_array().expect("rules").len(), 0);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/firewall/plans/{plan_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_end_user_cannot_apply_an_administrators_plan() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let plan = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/firewall/plans",
            Some(serde_json::json!({
                "name": "web",
                "scope": "admin",
                "rules": [rule("allow", "80")]
            })),
        )
        .await,
    )
    .await;
    let plan_id = plan["id"].as_str().expect("an id");

    let record = server(fixture.owner_id, fixture.node, "web");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/firewall/plans/{plan_id}/apply"),
        Some(serde_json::json!({ "server_id": record.id().to_string() })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn node_firewall_reports_unsupported_and_refuses_to_enable_it() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = fixture.node;

    let status = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/nodes/{node}/firewall"),
        None,
    )
    .await;
    assert_eq!(status.status(), StatusCode::OK);
    let status = json(status).await;
    assert_eq!(status["kind"], "unsupported");
    assert_eq!(status["supported"], false);
    assert_eq!(status["enabled"], false);

    let enable = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/nodes/{node}/firewall"),
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(enable.status(), StatusCode::SERVICE_UNAVAILABLE);

    let refused = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/nodes/{node}/firewall"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let malformed = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/nodes/not-a-node/firewall",
        None,
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_view_permission_reads_the_node_firewall_but_cannot_change_it() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let viewer = fixture
        .harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(viewer.id(), domain_access::Permission::FirewallView)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;
    let node = NodeId::new();

    let state_response = call(
        &app,
        "GET",
        &cookie,
        &format!("/api/v1/nodes/{node}/firewall"),
        None,
    )
    .await;
    assert_eq!(state_response.status(), StatusCode::OK);

    let refused = call(
        &app,
        "PUT",
        &cookie,
        &format!("/api/v1/nodes/{node}/firewall"),
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn server_firewall_shows_the_state_the_node_reports() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.set_provider_id(Some("vm-provider-1".to_owned()));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let mut node = domain_nodes::Node::new(
        fixture.node,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    node.record_snapshot(domain_nodes::StatusSnapshot {
        firewall: domain_nodes::FirewallStatus {
            available: true,
            error: None,
            instances: vec![domain_nodes::InstanceFirewallState {
                provider_id: "vm-provider-1".to_owned(),
                kind: "vm".to_owned(),
                public_ip: Some("198.51.100.10".to_owned()),
                public_ipv6: None,
                public_ipv6_prefix: None,
                private_cidr: "10.100.0.0/24".to_owned(),
                private_ip: "10.100.0.2".to_owned(),
                private_cidr_v6: None,
                private_ip_v6: None,
                enabled: true,
                public_ports: vec![domain_nodes::PublicPort {
                    protocol: "tcp".to_owned(),
                    port: 25565,
                }],
                rules: vec![domain_nodes::gateway::FirewallRuleSpec {
                    action: "allow".to_owned(),
                    protocol: "tcp".to_owned(),
                    source: "0.0.0.0/0".to_owned(),
                    destination: "0.0.0.0/0".to_owned(),
                    ports: "25565".to_owned(),
                }],
                mappings: vec![domain_nodes::DynamicPortMapping {
                    protocol: "udp".to_owned(),
                    public_port: 19132,
                    private_port: 19132,
                    description: "bedrock".to_owned(),
                    expires_at_unix_ms: 1_800_000_000_000,
                }],
            }],
        },
        ..domain_nodes::StatusSnapshot::default()
    });
    domain_nodes::NodeRepository::create(&*fixture.harness.nodes, &node)
        .await
        .expect("node stored");

    let response = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{}/firewall", record.id()),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let view = json(response).await;
    assert_eq!(view["enabled"], true);
    assert_eq!(view["rules"][0]["ports"], "25565");
    assert_eq!(view["forwarded_ports"][0]["port"], 25565);
    assert_eq!(view["mappings"][0]["description"], "bedrock");
}

#[tokio::test]
async fn server_firewall_records_a_node_refusal() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.set_provider_id(Some("vm-provider-1".to_owned()));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    fixture.harness.gateway.refuse("node rejected the rule set");

    let refused = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/servers/{}/firewall/rules", record.id()),
        Some(serde_json::json!({ "rules": [rule("allow", "80")] })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);

    let view = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/firewall", record.id()),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(view["rules"].as_array().expect("rules").len(), 0);
    assert!(
        view["refusal"]
            .as_str()
            .is_some_and(|reason| reason.contains("node rejected the rule set")),
        "{view}"
    );
}
