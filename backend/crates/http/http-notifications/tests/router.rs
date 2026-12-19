//! Router tests for per-server notification preferences.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_notifications::NotificationPreferenceRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_notifications::router())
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
    owner: String,
    other: String,
    owner_id: UserId,
    other_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let other = harness
        .state
        .auth
        .register("other@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        owner: login(&app, "owner@example.com", "pw").await,
        other: login(&app, "other@example.com", "pw").await,
        owner_id: owner.id(),
        other_id: other.id(),
        node,
        harness,
    }
}

#[tokio::test]
async fn preferences_default_disabled_and_update_round_trips() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = server(fixture.owner_id, fixture.node, "alpha");
    fixture
        .harness
        .servers
        .create(&server)
        .await
        .expect("stored");
    fixture.harness.grant_root_admin(fixture.other_id).await;
    let path = format!("/api/v1/servers/{}/notification-preferences", server.id());

    let response = call(&app, "GET", &fixture.owner, &path, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["manual_backup"], false);
    assert_eq!(body["scheduled_backup"], false);

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &path,
        Some(serde_json::json!({ "manual_backup": true, "scheduled_backup": true })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["manual_backup"], true);
    assert_eq!(body["scheduled_backup"], true);

    let response = call(&app, "GET", &fixture.owner, &path, None).await;
    let body = json(response).await;
    assert_eq!(body["manual_backup"], true);
    assert_eq!(body["scheduled_backup"], true);

    let response = call(&app, "GET", &fixture.other, &path, None).await;
    let body = json(response).await;
    assert_eq!(
        body["manual_backup"], false,
        "another user's preference is independent"
    );
    assert_eq!(body["scheduled_backup"], false);
}

#[tokio::test]
async fn preferences_are_scoped_to_one_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let first = server(fixture.owner_id, fixture.node, "alpha");
    let second = server(fixture.owner_id, fixture.node, "beta");
    fixture
        .harness
        .servers
        .create(&first)
        .await
        .expect("stored");
    fixture
        .harness
        .servers
        .create(&second)
        .await
        .expect("stored");

    let first_path = format!("/api/v1/servers/{}/notification-preferences", first.id());
    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &first_path,
        Some(serde_json::json!({ "manual_backup": true, "scheduled_backup": false })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let second_path = format!("/api/v1/servers/{}/notification-preferences", second.id());
    let response = call(&app, "GET", &fixture.owner, &second_path, None).await;
    let body = json(response).await;
    assert_eq!(body["manual_backup"], false);
    assert_eq!(body["scheduled_backup"], false);
}

#[tokio::test]
async fn invisible_server_is_not_found() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = server(fixture.owner_id, fixture.node, "alpha");
    fixture
        .harness
        .servers
        .create(&server)
        .await
        .expect("stored");
    let path = format!("/api/v1/servers/{}/notification-preferences", server.id());

    let response = call(&app, "GET", &fixture.other, &path, None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = call(
        &app,
        "PUT",
        &fixture.other,
        &path,
        Some(serde_json::json!({ "manual_backup": true, "scheduled_backup": true })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        fixture
            .harness
            .notification_preferences
            .find(fixture.other_id, server.id())
            .await
            .expect("lookup"),
        None,
        "a refused request stores nothing"
    );
}
