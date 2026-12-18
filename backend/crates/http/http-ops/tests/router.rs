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

async fn call_json(
    app: &Router,
    method: &str,
    path: &str,
    cookie: &str,
    body: &serde_json::Value,
) -> Response {
    send(
        app,
        Request::builder()
            .method(method)
            .uri(path)
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await
}

async fn bytes(response: Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body")
        .to_vec()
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

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers listing, tailing, downloading, deleting, and uploading logs"
)]
async fn admin_lists_tails_downloads_and_deletes_panel_logs() {
    let (harness, app, cookie) = admin_harness().await;
    let panel = concat!(
        "2026-12-18T10:00:00Z  INFO leaf: started\n",
        "2026-12-18T10:00:01Z  WARN leaf: slow\n",
        "2026-12-18T10:00:02Z ERROR leaf: failed\n",
    );
    harness.panel_logs.seed("panel.log", panel);
    harness
        .panel_logs
        .seed("worker.log", "2026-12-18T10:00:00Z  INFO leaf: job ran\n");

    let listed = call(&app, "GET", "/api/v1/panel/logs", &cookie).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let body = json(listed).await;
    let files = body["data"].as_array().expect("a list of logs");
    assert_eq!(files.len(), 2);
    assert_eq!(body["meta"]["total"], 2);
    assert_eq!(files[0]["name"], "panel.log");
    assert_eq!(
        files[0]["size_bytes"].as_u64(),
        Some(u64::try_from(panel.len()).expect("size fits"))
    );
    assert_eq!(files[0]["levels"]["info"], 1);
    assert_eq!(files[0]["levels"]["warning"], 1);
    assert_eq!(files[0]["levels"]["error"], 1);
    assert_eq!(files[1]["name"], "worker.log");
    assert_eq!(files[1]["levels"]["info"], 1);

    let filtered = call(
        &app,
        "GET",
        "/api/v1/panel/logs?name=worker&per_page=1&sort=name&direction=desc",
        &cookie,
    )
    .await;
    let filtered = json(filtered).await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["name"], "worker.log");
    assert_eq!(filtered["meta"]["total"], 1);

    let tail = call(
        &app,
        "GET",
        "/api/v1/panel/logs/panel.log/tail?lines=2",
        &cookie,
    )
    .await;
    assert_eq!(tail.status(), StatusCode::OK);
    let body = json(tail).await;
    assert_eq!(body["name"], "panel.log");
    let lines = body["lines"].as_array().expect("tail lines");
    assert_eq!(lines.len(), 2);
    assert!(lines[0].as_str().expect("line").ends_with("slow"));
    assert!(lines[1].as_str().expect("line").ends_with("failed"));

    let download = call(
        &app,
        "GET",
        "/api/v1/panel/logs/panel.log/download",
        &cookie,
    )
    .await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(
        download
            .headers()
            .get("content-type")
            .expect("content type"),
        "text/plain; charset=utf-8"
    );
    assert!(
        download
            .headers()
            .get("content-disposition")
            .expect("disposition")
            .to_str()
            .expect("ascii")
            .contains("panel.log")
    );
    assert_eq!(bytes(download).await, panel.as_bytes());

    let bad_name = call(
        &app,
        "GET",
        "/api/v1/panel/logs/notes.txt/download",
        &cookie,
    )
    .await;
    assert_eq!(bad_name.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bad_lines = call(
        &app,
        "GET",
        "/api/v1/panel/logs/panel.log/tail?lines=0",
        &cookie,
    )
    .await;
    assert_eq!(bad_lines.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let deleted = call(&app, "DELETE", "/api/v1/panel/logs/worker.log", &cookie).await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let listed = json(call(&app, "GET", "/api/v1/panel/logs", &cookie).await).await;
    assert_eq!(listed["data"].as_array().expect("logs").len(), 1);

    let bulk = call_json(
        &app,
        "POST",
        "/api/v1/panel/logs/delete",
        &cookie,
        &serde_json::json!({ "files": ["panel.log"] }),
    )
    .await;
    assert_eq!(bulk.status(), StatusCode::OK);
    assert_eq!(json(bulk).await["deleted"], 1);
    let listed = json(call(&app, "GET", "/api/v1/panel/logs", &cookie).await).await;
    assert_eq!(listed["data"].as_array().expect("logs").len(), 0);
}

#[tokio::test]
async fn panel_log_view_and_delete_permissions_are_enforced() {
    let harness = Harness::new(NodeId::new());
    let viewer = harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    harness.grant(viewer.id(), Permission::LogList).await;
    harness.grant(viewer.id(), Permission::LogView).await;
    let deleter = harness
        .state
        .auth
        .register("deleter@example.com", "pw")
        .await
        .expect("registers");
    harness.grant(deleter.id(), Permission::LogDelete).await;
    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    harness
        .panel_logs
        .seed("panel.log", "2026-12-18T10:00:00Z  INFO leaf: started\n");
    let app = app(&harness);
    let viewer_cookie = login(&app, "viewer@example.com", "pw").await;
    let deleter_cookie = login(&app, "deleter@example.com", "pw").await;
    let regular_cookie = login(&app, "user@example.com", "pw").await;

    for (method, path) in [
        ("GET", "/api/v1/panel/logs"),
        ("GET", "/api/v1/panel/logs/panel.log/tail"),
        ("GET", "/api/v1/panel/logs/panel.log/download"),
        ("DELETE", "/api/v1/panel/logs/panel.log"),
    ] {
        let response = call(&app, method, path, &regular_cookie).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }

    assert_eq!(
        call(&app, "GET", "/api/v1/panel/logs", &viewer_cookie)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/v1/panel/logs/panel.log/tail",
            &viewer_cookie
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/v1/panel/logs/panel.log/download",
            &viewer_cookie
        )
        .await
        .status(),
        StatusCode::OK
    );
    let refused = call(
        &app,
        "DELETE",
        "/api/v1/panel/logs/panel.log",
        &viewer_cookie,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused_bulk = call_json(
        &app,
        "POST",
        "/api/v1/panel/logs/delete",
        &viewer_cookie,
        &serde_json::json!({ "files": ["panel.log"] }),
    )
    .await;
    assert_eq!(refused_bulk.status(), StatusCode::FORBIDDEN);
    assert!(harness.panel_logs.contents("panel.log").is_some());

    let removed = call(
        &app,
        "DELETE",
        "/api/v1/panel/logs/panel.log",
        &deleter_cookie,
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(harness.panel_logs.contents("panel.log").is_none());
}

#[tokio::test]
async fn panel_log_upload_returns_the_link_and_reports_unreachable_support() {
    let (harness, app, cookie) = admin_harness().await;
    let contents = "2026-12-18T10:00:00Z  INFO leaf: started\n";
    harness.panel_logs.seed("panel.log", contents);
    harness
        .log_uploader
        .set_link("https://support.example/logs/42");

    let uploaded = call(&app, "POST", "/api/v1/panel/logs/panel.log/upload", &cookie).await;
    assert_eq!(uploaded.status(), StatusCode::OK);
    let body = json(uploaded).await;
    assert_eq!(body["name"], "panel.log");
    assert_eq!(body["url"], "https://support.example/logs/42");
    let uploads = harness.log_uploader.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].0, "panel.log");
    assert_eq!(uploads[0].1, contents.as_bytes());

    harness.log_uploader.set_failure(Some("connection refused"));
    let failed = call(&app, "POST", "/api/v1/panel/logs/panel.log/upload", &cookie).await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    let problem = json(failed).await;
    assert_eq!(problem["status"], 503);
    assert_eq!(
        harness.panel_logs.contents("panel.log").as_deref(),
        Some(contents)
    );

    let missing = call(
        &app,
        "POST",
        "/api/v1/panel/logs/missing.log/upload",
        &cookie,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
