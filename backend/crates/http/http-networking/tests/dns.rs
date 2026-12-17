//! Router tests for the DNS endpoints: servers, zones, records, plans,
//! reverse DNS, and domain forwarding.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_networking::router())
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

async fn post(app: &Router, cookie: &str, path: &str, body: serde_json::Value) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json")
            .header("cookie", cookie)
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await
}

async fn get(app: &Router, cookie: &str, path: &str) -> Response {
    send(
        app,
        Request::builder()
            .method("GET")
            .uri(path)
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await
}

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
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
    harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
    }
}

#[tokio::test]
async fn registering_a_dns_server_omits_the_password_and_rejects_bad_addresses() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json(response).await;
    assert_eq!(created["address"], "10.0.0.10");
    assert_eq!(created["role"], "primary");
    assert!(created.get("password").is_none());

    let list = json(get(&app, &fixture.admin, "/api/v1/dns-servers").await).await;
    let entries = list["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].get("password").is_none());

    let bad = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "not-an-ip",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let missing = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 0,
            "database": "",
            "username": "",
            "password": ""
        }),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let non_admin = post(
        &app,
        &fixture.owner,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;
    assert_eq!(non_admin.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn testing_a_dns_server_reports_reachability() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = json(
        post(
            &app,
            &fixture.admin,
            "/api/v1/dns-servers",
            serde_json::json!({
                "name": "pdns",
                "address": "10.0.0.10",
                "port": 3306,
                "database": "pdns",
                "username": "pdns",
                "password": "secret"
            }),
        )
        .await,
    )
    .await;
    let id = created["id"].as_str().expect("an id");
    let result = json(
        post(
            &app,
            &fixture.admin,
            &format!("/api/v1/dns-servers/{id}/test"),
            serde_json::json!({}),
        )
        .await,
    )
    .await;
    assert_eq!(result["reachable"], true);
    assert_eq!(result["authenticated"], true);
}

#[tokio::test]
async fn zones_require_a_registered_server_and_accept_records() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-zones",
        serde_json::json!({ "domain": "example.com" }),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;

    let created = post(
        &app,
        &fixture.owner,
        "/api/v1/dns-zones",
        serde_json::json!({ "domain": "example.com" }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let zone = json(created).await;
    let records = zone["records"].as_array().expect("records");
    assert_eq!(records.len(), 2);
    let zone_id = zone["id"].as_str().expect("zone id");

    let added = post(
        &app,
        &fixture.owner,
        &format!("/api/v1/dns-zones/{zone_id}/records"),
        serde_json::json!({
            "name": "www",
            "type": "A",
            "value": "203.0.113.10"
        }),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let zone = json(added).await;
    assert!(
        zone["records"]
            .as_array()
            .expect("records")
            .iter()
            .any(|record| record["name"] == "www" && record["type"] == "A")
    );

    let invalid = post(
        &app,
        &fixture.owner,
        &format!("/api/v1/dns-zones/{zone_id}/records"),
        serde_json::json!({
            "name": "www",
            "type": "A",
            "value": "not-an-ip"
        }),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let zones = json(get(&app, &fixture.owner, "/api/v1/dns-zones").await).await;
    assert_eq!(zones["data"].as_array().expect("zones").len(), 1);
    let other = json(
        get(
            &app,
            &login(&app, "stranger@example.com", "pw").await,
            "/api/v1/dns-zones",
        )
        .await,
    )
    .await;
    assert_eq!(other["data"].as_array().expect("zones").len(), 0);
}

#[tokio::test]
async fn dns_plans_validate_fields_and_require_a_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let no_server = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-plans",
        serde_json::json!({
            "name": "small",
            "max_zones": 2,
            "max_records_per_domain": 50,
            "default_ttl": 300
        }),
    )
    .await;
    assert_eq!(no_server.status(), StatusCode::CONFLICT);

    post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;

    let missing = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-plans",
        serde_json::json!({
            "name": "",
            "max_zones": 0,
            "max_records_per_domain": 0,
            "default_ttl": 0
        }),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let created = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-plans",
        serde_json::json!({
            "name": "small",
            "max_zones": 1,
            "max_records_per_domain": 10,
            "default_ttl": 300
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let plan = json(created).await;
    assert_eq!(plan["max_zones"], 1);

    let duplicate = post(
        &app,
        &fixture.admin,
        "/api/v1/dns-plans",
        serde_json::json!({
            "name": "small",
            "max_zones": 1,
            "max_records_per_domain": 10,
            "default_ttl": 300
        }),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let plan_id = plan["id"].as_str().expect("plan id");
    let first = post(
        &app,
        &fixture.owner,
        "/api/v1/dns-zones",
        serde_json::json!({ "domain": "one.example", "plan_id": plan_id }),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = post(
        &app,
        &fixture.owner,
        "/api/v1/dns-zones",
        serde_json::json!({ "domain": "two.example", "plan_id": plan_id }),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn reverse_dns_creates_a_zone_and_sets_ptrs() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    post(
        &app,
        &fixture.admin,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "pdns",
            "address": "10.0.0.10",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;
    let pool = json(
        post(
            &app,
            &fixture.admin,
            "/api/v1/ip-pools",
            serde_json::json!({
                "name": "public",
                "cidr": "203.0.113.0/24",
                "gateway": "203.0.113.1"
            }),
        )
        .await,
    )
    .await;
    let pool_id = pool["id"].as_str().expect("pool id");
    post(
        &app,
        &fixture.admin,
        &format!("/api/v1/ip-pools/{pool_id}/addresses"),
        serde_json::json!({ "address": "203.0.113.10" }),
    )
    .await;

    let zone = post(
        &app,
        &fixture.admin,
        "/api/v1/dns/reverse",
        serde_json::json!({ "pool_id": pool_id, "ttl": 300 }),
    )
    .await;
    assert_eq!(zone.status(), StatusCode::OK);
    let zone = json(zone).await;
    assert_eq!(zone["reverse"], true);
    assert_eq!(zone["domain"], "113.0.203.in-addr.arpa");

    let updated = post(
        &app,
        &fixture.admin,
        "/api/v1/dns/ptr",
        serde_json::json!({
            "pool_id": pool_id,
            "address": "203.0.113.10",
            "ptr": "host.example.com."
        }),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let zones = json(get(&app, &fixture.admin, "/api/v1/dns-zones").await).await;
    let reverse = zones["data"]
        .as_array()
        .expect("zones")
        .iter()
        .find(|zone| zone["reverse"] == true)
        .expect("reverse zone");
    assert!(
        reverse["records"]
            .as_array()
            .expect("records")
            .iter()
            .any(|record| record["type"] == "PTR" && record["value"] == "host.example.com.")
    );
}

#[tokio::test]
async fn forwarding_refuses_duplicates_and_can_be_removed() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let owner_id = fixture.owner_id;
    let node = NodeId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner_id),
        node,
        "web".to_owned(),
        ServerKind::Vm,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("valid spec"),
    )
    .expect("valid server");
    server.mark_running().expect("runs");
    fixture
        .harness
        .servers
        .create(&server)
        .await
        .expect("stored");

    let created = post(
        &app,
        &fixture.owner,
        "/api/v1/domain-forwardings",
        serde_json::json!({
            "server_id": server.id().to_string(),
            "domain": "app.example.com",
            "protocol": "https",
            "port": 8443,
            "target": "203.0.113.10"
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let entry = json(created).await;
    assert_eq!(entry["target_url"], "https://203.0.113.10:8443");
    let id = entry["id"].as_str().expect("id");

    let duplicate = post(
        &app,
        &fixture.owner,
        "/api/v1/domain-forwardings",
        serde_json::json!({
            "server_id": server.id().to_string(),
            "domain": "app.example.com",
            "protocol": "http",
            "port": 8443,
            "target": "203.0.113.10"
        }),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let listed = json(get(&app, &fixture.owner, "/api/v1/domain-forwardings").await).await;
    assert_eq!(listed["data"].as_array().expect("entries").len(), 1);

    let stranger = login(&app, "stranger@example.com", "pw").await;
    let other = json(get(&app, &stranger, "/api/v1/domain-forwardings").await).await;
    assert_eq!(other["data"].as_array().expect("entries").len(), 0);

    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/domain-forwardings/{id}"))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let listed = json(get(&app, &fixture.owner, "/api/v1/domain-forwardings").await).await;
    assert_eq!(listed["data"].as_array().expect("entries").len(), 0);
}

#[tokio::test]
async fn a_list_permission_reads_dns_servers_but_cannot_create_them() {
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
        .grant(viewer.id(), domain_access::Permission::DnsList)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;

    let listed = get(&app, &cookie, "/api/v1/dns-servers").await;
    assert_eq!(listed.status(), StatusCode::OK);

    let refused = post(
        &app,
        &cookie,
        "/api/v1/dns-servers",
        serde_json::json!({
            "name": "primary",
            "address": "10.0.0.5",
            "port": 3306,
            "database": "pdns",
            "username": "pdns",
            "password": "secret"
        }),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}
