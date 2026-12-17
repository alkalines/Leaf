//! Router tests: personal API key creation, metadata-only listing, revocation,
//! organization keys, admin listing, and bearer authentication.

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
        .merge(http_api_keys::router())
        .merge(http_organizations::router())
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

async fn login(app: &Router, identifier: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{identifier}","password":"{password}"}}"#);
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

#[tokio::test]
async fn a_user_creates_a_key_sees_the_secret_once_and_lists_metadata() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(user.id()).await;
    let cookie = login(&app, "owner@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/api-keys")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"ci","scope":["node list"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let secret = created["secret"].as_str().expect("a secret").to_owned();
    assert!(secret.starts_with("leaf_"), "{secret}");
    assert_eq!(created["key"]["name"], "ci");
    assert_eq!(created["key"]["scope"][0], "node list");

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/api-keys")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    let text = page.to_string();
    assert!(
        !text.contains(&secret),
        "the secret is never listed: {text}"
    );
    assert_eq!(page["data"][0]["name"], "ci");
    assert!(page["data"][0].get("secret").is_none());
    let id = page["data"][0]["id"].as_str().expect("an id").to_owned();

    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/api-keys/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_bearer_key_authenticates_and_a_revoked_key_is_401() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(user.id()).await;
    let cookie = login(&app, "owner@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/api-keys")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"ci","scope":["root admin"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let created = json(created).await;
    let secret = created["secret"].as_str().expect("a secret").to_owned();
    let id = created["key"]["id"].as_str().expect("an id").to_owned();

    let authenticated = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/permissions")
            .header("authorization", format!("Bearer {secret}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        authenticated.status(),
        StatusCode::OK,
        "{:?}",
        authenticated.status()
    );

    let unknown = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/permissions")
            .header("authorization", "Bearer leaf_nope")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);

    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/api-keys/{id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    let after = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/permissions")
            .header("authorization", format!("Bearer {secret}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_scope_the_caller_does_not_hold_is_403() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/api-keys")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"escalate","scope":["user delete"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_organization_owner_creates_a_key_and_a_member_is_refused() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(owner.id()).await;
    let member = harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let member_cookie = login(&app, "member@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/organizations")
            .header("cookie", &owner_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Acme","slug":"acme"}"#))
            .expect("a valid request"),
    )
    .await;
    let org_id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{org_id}/members"))
            .header("cookie", &owner_cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"user_id":"{}","role":"member"}}"#,
                member.id()
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::NO_CONTENT);

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{org_id}/api-keys"))
            .header("cookie", &owner_cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"org","scope":["node list"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    assert_eq!(created["key"]["organization_id"], org_id);
    assert!(created["key"]["owner_id"].is_null());

    let refused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{org_id}/api-keys"))
            .header("cookie", &member_cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"nope","scope":["node list"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_administrator_lists_and_revokes_every_key() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let plain = harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    harness
        .grant(plain.id(), domain_access::Permission::ApiKeyCreate)
        .await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let plain_cookie = login(&app, "plain@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/api-keys")
            .header("cookie", &plain_cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"mine","scope":["api-key create"],"allowed_ips":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["key"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/admin/api-keys")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    assert_eq!(json(listed).await["meta"]["total"], 1);

    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/admin/api-keys/{id}"))
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
}
