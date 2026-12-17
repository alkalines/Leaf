//! Router tests for the panel security endpoints that remain on the merged
//! auth stack: LDAP directory settings, login throttling, and support access.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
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
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");

    serde_json::from_slice(&body).expect("a json document")
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the helper owns the request body it serializes"
)]
fn post_json(path: &str, cookie: Option<&str>, body: serde_json::Value) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    builder
        .body(Body::from(body.to_string()))
        .expect("a valid request")
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the helper owns the request body it serializes"
)]
fn put_json(path: &str, cookie: Option<&str>, body: serde_json::Value) -> Request<Body> {
    let mut builder = Request::builder()
        .method("PUT")
        .uri(path)
        .header("content-type", "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    builder
        .body(Body::from(body.to_string()))
        .expect("a valid request")
}

fn get(path: &str, cookie: &str) -> Request<Body> {
    Request::builder()
        .uri(path)
        .header("cookie", cookie)
        .body(Body::empty())
        .expect("a valid request")
}

async fn login(app: &Router, identifier: &str, password: &str) -> String {
    let response = send(
        app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "identifier": identifier, "password": password }),
        ),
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

async fn setup() -> (Harness, Router, String, String) {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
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
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let user_cookie = login(&app, "user@example.com", "pw").await;
    (harness, app, admin_cookie, user_cookie)
}

#[tokio::test]
async fn ldap_settings_are_admin_only_validated_and_used_for_login() {
    let (harness, app, admin, user) = setup().await;

    let forbidden = send(&app, get("/api/v1/security/ldap", &user)).await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    let incomplete = send(
        &app,
        put_json(
            "/api/v1/security/ldap",
            Some(&admin),
            serde_json::json!({
                "enabled": true,
                "server": "",
                "port": 389,
                "bind_dn": "",
                "user_search_base": "",
                "use_tls": false
            }),
        ),
    )
    .await;
    assert_eq!(incomplete.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let saved = send(
        &app,
        put_json(
            "/api/v1/security/ldap",
            Some(&admin),
            serde_json::json!({
                "enabled": true,
                "server": "ldap.example.com",
                "port": 636,
                "bind_dn": "cn=admin,dc=example,dc=com",
                "bind_password": "directory-secret",
                "user_search_base": "ou=people,dc=example,dc=com",
                "use_tls": true
            }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let view = json(saved).await;
    assert_eq!(view["has_bind_password"], true);
    assert!(view.get("bind_password").is_none());

    let loaded = send(&app, get("/api/v1/security/ldap", &admin)).await;
    assert_eq!(loaded.status(), StatusCode::OK);
    let loaded = json(loaded).await;
    assert_eq!(loaded["enabled"], true);
    assert_eq!(loaded["server"], "ldap.example.com");
    assert_eq!(loaded["has_bind_password"], true);

    harness
        .directory
        .accept_password(Some("directory-pw".to_owned()));

    let ok = send(
        &app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "identifier": "user@example.com", "password": "directory-pw" }),
        ),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);

    let bad = send(
        &app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "identifier": "user@example.com", "password": "wrong" }),
        ),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn throttle_settings_ban_repeated_failures_and_recover_after_the_wait() {
    let (harness, app, admin, user) = setup().await;

    let forbidden = send(
        &app,
        put_json(
            "/api/v1/security/throttle",
            Some(&user),
            serde_json::json!({ "max_attempts": 2, "ban_seconds": 60 }),
        ),
    )
    .await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    let saved = send(
        &app,
        put_json(
            "/api/v1/security/throttle",
            Some(&admin),
            serde_json::json!({ "max_attempts": 2, "ban_seconds": 60 }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["max_attempts"], 2);

    let loaded = send(&app, get("/api/v1/security/throttle", &admin)).await;
    assert_eq!(loaded.status(), StatusCode::OK);
    assert_eq!(json(loaded).await["ban_seconds"], 60);

    for _ in 0..2 {
        let failed = send(
            &app,
            post_json(
                "/api/v1/sessions",
                None,
                serde_json::json!({ "identifier": "user@example.com", "password": "wrong" }),
            ),
        )
        .await;
        assert_eq!(failed.status(), StatusCode::UNAUTHORIZED);
    }

    let banned = send(
        &app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "identifier": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    assert_eq!(banned.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = json(banned).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    harness.fixed_clock.advance(61);
    let recovered = send(
        &app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "identifier": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    assert_eq!(recovered.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_support_token_opens_a_session_that_ends_when_the_grant_is_revoked() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    let (_grant, token) = harness
        .state
        .panel
        .grant_support_access(admin.id(), 1)
        .await
        .expect("granted");

    let wrong = send(
        &app,
        post_json(
            "/api/v1/sessions/support",
            None,
            serde_json::json!({ "token": "not-the-token" }),
        ),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let opened = send(
        &app,
        post_json(
            "/api/v1/sessions/support",
            None,
            serde_json::json!({ "token": token }),
        ),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);
    let cookie = opened
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned();

    let me = send(&app, get("/api/v1/users/me", &cookie)).await;
    assert_eq!(me.status(), StatusCode::OK);

    harness
        .state
        .panel
        .revoke_support_access(admin.id())
        .await
        .expect("revoked");
    let me = send(&app, get("/api/v1/users/me", &cookie)).await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
}
