//! Router tests for the panel health page and the protected health endpoint.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::Permission;
use http_core::AppState;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    app_with_state(harness, harness.state.clone())
}

fn app_with_state(harness: &Harness, state: AppState) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_ops::router())
        .merge(http_ops::health_router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(state)
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");

    serde_json::from_slice(&bytes).expect("a json document")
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

async fn call(app: &Router, method: &str, path: &str, cookie: &str) -> Response {
    send(
        app,
        Request::builder()
            .method(method)
            .uri(path)
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await
}

fn check<'a>(body: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    body["checks"]
        .as_array()
        .expect("a checks array")
        .iter()
        .find(|check| check["id"] == id)
        .expect("the check appears")
}

async fn admin_harness() -> (Harness, Router, String) {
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
    (harness, app, cookie)
}

#[tokio::test]
async fn admin_health_page_lists_every_check_and_marks_failures() {
    let (harness, app, cookie) = admin_harness().await;

    let response = call(&app, "GET", "/api/v1/panel/health", &cookie).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["checks"].as_array().map(Vec::len), Some(16));
    assert_eq!(check(&body, "node_versions")["status"], "skipped");

    harness
        .health_probe
        .set_database_error(Some("database unreachable"));
    let response = call(&app, "GET", "/api/v1/panel/health", &cookie).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["status"], "failed");
    assert_eq!(check(&body, "database")["status"], "failed");
}

#[tokio::test]
async fn refresh_reruns_the_checks() {
    let (harness, app, cookie) = admin_harness().await;

    let first = call(&app, "GET", "/api/v1/panel/health", &cookie).await;
    assert_eq!(json(first).await["status"], "ok");

    harness
        .health_probe
        .set_database_error(Some("database unreachable"));
    let refreshed = call(&app, "POST", "/api/v1/panel/health/refresh", &cookie).await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    let body = json(refreshed).await;
    assert_eq!(body["status"], "failed");
    assert_eq!(check(&body, "database")["status"], "failed");

    harness.health_probe.set_database_error(None);
    let recovered = call(&app, "POST", "/api/v1/panel/health/refresh", &cookie).await;
    assert_eq!(json(recovered).await["status"], "ok");
}

#[tokio::test]
async fn health_view_permission_is_required() {
    let harness = Harness::new(NodeId::new());
    let user = harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let app = app(&harness);
    let cookie = login(&app, "user@example.com", "pw").await;

    let refused = call(&app, "GET", "/api/v1/panel/health", &cookie).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    harness.grant(user.id(), Permission::HealthView).await;
    let allowed = call(&app, "GET", "/api/v1/panel/health", &cookie).await;
    assert_eq!(allowed.status(), StatusCode::OK);
}

#[tokio::test]
async fn protected_health_endpoint_requires_the_configured_secret() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let mut state = harness.state.clone();
    state.health_secret = Some("monitor-secret".to_owned());
    let app = app_with_state(&harness, state);

    let missing = send(
        &app,
        Request::builder()
            .uri("/health")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::FORBIDDEN);

    let wrong = send(
        &app,
        Request::builder()
            .uri("/health?token=wrong")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let allowed = send(
        &app,
        Request::builder()
            .uri("/health")
            .header("authorization", "Bearer monitor-secret")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(json(allowed).await["status"], "ok");

    harness
        .health_probe
        .set_database_error(Some("database unreachable"));
    let failed = send(
        &app,
        Request::builder()
            .uri("/health?token=monitor-secret")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(json(failed).await["status"], "failed");
}

#[tokio::test]
async fn an_unconfigured_secret_leaves_the_health_endpoint_open() {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/health")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["status"], "ok");
}
