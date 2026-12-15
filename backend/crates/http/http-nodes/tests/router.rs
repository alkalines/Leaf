//! Router tests: no session is `401`, a non-admin on an admin route is `403`.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_servers::ServerRepository;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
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
    let body = format!(r#"{{"email":"{email}","password":"{password}"}}"#);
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
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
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
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");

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
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");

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
        owner,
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
async fn logging_in_and_reading_the_current_session_round_trips() {
    let harness = Harness::new(NodeId::new());
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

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
