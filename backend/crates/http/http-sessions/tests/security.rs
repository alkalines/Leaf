//! Router tests for the panel security endpoints: email second factors, LDAP,
//! social login, throttling, SSO, device sessions, and password reset.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_users::UserRepository as _;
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

async fn login(app: &Router, email: &str, password: &str) -> String {
    let response = send(
        app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "email": email, "password": password }),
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

/// Extract the code from the latest delivered mail.
fn last_code(harness: &Harness) -> String {
    let message = harness
        .mailer
        .messages()
        .last()
        .cloned()
        .expect("a delivered message");
    message
        .body
        .split_whitespace()
        .find(|word| {
            word.chars().all(|c| c.is_ascii_alphanumeric())
                && word.len() >= 6
                && word.chars().any(|c| c.is_ascii_digit())
        })
        .map(|word| word.trim_end_matches('.').to_owned())
        .expect("a code in the message body")
}

async fn setup() -> (Harness, Router, String, String) {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let admin = login(&app, "admin@example.com", "pw").await;
    let user = login(&app, "user@example.com", "pw").await;
    (harness, app, admin, user)
}

#[tokio::test]
async fn email_code_completes_login() {
    let (harness, app, _admin, user) = setup().await;
    let enabled = send(
        &app,
        post_json(
            "/api/v1/users/me/email-two-factor",
            Some(&user),
            serde_json::json!({ "enabled": true }),
        ),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::NO_CONTENT);

    let first = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(json(first).await["status"], "email_code_required");

    let code = last_code(&harness);
    let second = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "password": "pw",
                "email_code": code
            }),
        ),
    )
    .await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(json(second).await["status"], "authenticated");
}

#[tokio::test]
async fn expired_or_reused_email_code_is_refused() {
    let (harness, app, _admin, user) = setup().await;
    send(
        &app,
        post_json(
            "/api/v1/users/me/email-two-factor",
            Some(&user),
            serde_json::json!({ "enabled": true }),
        ),
    )
    .await;
    send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    let code = last_code(&harness);

    let accepted = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "password": "pw",
                "email_code": code
            }),
        ),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);

    let reused = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "password": "pw",
                "email_code": code
            }),
        ),
    )
    .await;
    assert_eq!(reused.status(), StatusCode::UNAUTHORIZED);

    // A fresh code that expires before use is refused too.
    send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    let fresh = last_code(&harness);
    harness.fixed_clock.advance(601);
    let expired = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "password": "pw",
                "email_code": fresh
            }),
        ),
    )
    .await;
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn admin_disable_two_factor_is_logged() {
    let (harness, app, admin, user) = setup().await;
    send(
        &app,
        post_json(
            "/api/v1/users/me/email-two-factor",
            Some(&user),
            serde_json::json!({ "enabled": true }),
        ),
    )
    .await;
    let target = harness
        .users
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|account| account.email().as_str() == "user@example.com")
        .expect("the user account");

    let disabled = send(
        &app,
        post_json(
            &format!("/api/v1/users/{}/disable-two-factor", target.id()),
            Some(&admin),
            serde_json::json!({}),
        ),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::NO_CONTENT);

    let stored = harness
        .users
        .find_by_id(target.id())
        .await
        .expect("reads")
        .expect("exists");
    assert!(stored.totp_secret().is_none());
    assert!(!stored.email_two_factor());

    let logs = harness
        .state
        .operations
        .logs(&domain_operations::AuditLogFilter::default())
        .await
        .expect("logs");
    assert!(
        logs.iter()
            .any(|entry| entry.action() == "disable two-factor")
    );
}

#[tokio::test]
async fn ldap_login_succeeds_and_refuses_wrong_credentials() {
    let (harness, app, admin, _user) = setup().await;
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

    harness
        .directory
        .accept_password(Some("directory-pw".to_owned()));

    let ok = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "directory-pw" }),
        ),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);

    let bad = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "wrong" }),
        ),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn social_login_requires_client_id_and_secret() {
    let (_harness, app, admin, _user) = setup().await;
    let incomplete = send(
        &app,
        put_json(
            "/api/v1/security/social",
            Some(&admin),
            serde_json::json!({ "enabled": true, "client_id": "", "client_secret": "", "callback_url": "https://panel.example.com/callback" }),
        ),
    )
    .await;
    assert_eq!(incomplete.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let saved = send(
        &app,
        put_json(
            "/api/v1/security/social",
            Some(&admin),
            serde_json::json!({
                "enabled": true,
                "client_id": "client-id",
                "client_secret": "client-secret",
                "callback_url": "https://panel.example.com/callback"
            }),
        ),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let view = json(saved).await;
    assert_eq!(view["enabled"], true);
    assert_eq!(view["has_client_secret"], true);
    assert!(view.get("client_secret").is_none());
}

#[tokio::test]
async fn throttle_bans_after_repeated_failures_and_clears_after_the_wait() {
    let (harness, app, admin, _user) = setup().await;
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

    for _ in 0..2 {
        let failed = send(
            &app,
            post_json(
                "/api/v1/sessions/login",
                None,
                serde_json::json!({ "email": "user@example.com", "password": "wrong" }),
            ),
        )
        .await;
        assert_eq!(failed.status(), StatusCode::UNAUTHORIZED);
    }

    let banned = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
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
    let ok = send(
        &app,
        post_json(
            "/api/v1/sessions/login",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
}

#[tokio::test]
async fn sso_token_logs_in_and_refuses_expired_and_forged_tokens() {
    let (harness, app, _admin, user) = setup().await;
    let issued = send(
        &app,
        post_json(
            "/api/v1/users/me/sso-token",
            Some(&user),
            serde_json::json!({}),
        ),
    )
    .await;
    assert_eq!(issued.status(), StatusCode::OK);
    let token = json(issued).await["token"]
        .as_str()
        .expect("a token")
        .to_owned();

    let forged = send(
        &app,
        post_json(
            "/api/v1/sessions/sso",
            None,
            serde_json::json!({ "token": format!("{token}0") }),
        ),
    )
    .await;
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);

    let ok = send(
        &app,
        post_json(
            "/api/v1/sessions/sso",
            None,
            serde_json::json!({ "token": token }),
        ),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(json(ok).await["email"], "user@example.com");

    harness.fixed_clock.advance(301);
    let expired = send(
        &app,
        post_json(
            "/api/v1/sessions/sso",
            None,
            serde_json::json!({ "token": token }),
        ),
    )
    .await;
    assert_eq!(expired.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn revoking_a_device_session_stops_it_authenticating() {
    let (_harness, app, _admin, first) = setup().await;
    let second = login(&app, "user@example.com", "pw").await;

    let listed = send(&app, get("/api/v1/users/me/sessions", &second)).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let sessions = json(listed).await;
    let items = sessions.as_array().expect("a list");
    assert_eq!(items.len(), 2, "{sessions}");
    assert_eq!(items[0]["device"], "unknown");

    let other = items
        .iter()
        .map(|item| item["id"].as_str().expect("an id"))
        .collect::<Vec<_>>();
    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/users/me/sessions/{}", other[0]))
            .header("cookie", &second)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    // The revoked device's cookie no longer authenticates.
    let response = send(&app, get("/api/v1/sessions/current", &first)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn password_reset_with_a_token_revokes_sessions_and_refuses_reuse() {
    let (harness, app, _admin, user) = setup().await;
    let requested = send(
        &app,
        post_json(
            "/api/v1/sessions/password-reset/request",
            None,
            serde_json::json!({ "email": "user@example.com" }),
        ),
    )
    .await;
    assert_eq!(requested.status(), StatusCode::NO_CONTENT);
    let code = last_code(&harness);

    let reset = send(
        &app,
        post_json(
            "/api/v1/sessions/password-reset",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "code": code,
                "new_password": "new-pw"
            }),
        ),
    )
    .await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);

    // The old password no longer works; the new one does.
    let old = send(
        &app,
        post_json(
            "/api/v1/sessions",
            None,
            serde_json::json!({ "email": "user@example.com", "password": "pw" }),
        ),
    )
    .await;
    assert_eq!(old.status(), StatusCode::UNAUTHORIZED);
    let fresh = login(&app, "user@example.com", "new-pw").await;

    // The earlier session was revoked by the reset.
    let response = send(&app, get("/api/v1/sessions/current", &user)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = send(&app, get("/api/v1/sessions/current", &fresh)).await;
    assert_eq!(response.status(), StatusCode::OK);

    let reused = send(
        &app,
        post_json(
            "/api/v1/sessions/password-reset",
            None,
            serde_json::json!({
                "email": "user@example.com",
                "code": code,
                "new_password": "another-pw"
            }),
        ),
    )
    .await;
    assert_eq!(reused.status(), StatusCode::FORBIDDEN);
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
