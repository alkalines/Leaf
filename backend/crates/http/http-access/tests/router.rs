//! Router tests: the permission catalog, role CRUD, assignments and the
//! permission checks behind every endpoint.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Permission, RoleRepository as _};
use domain_users::UserRepository as _;
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_access::router())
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

async fn account(harness: &Harness, email: &str, password: &str) -> UserId {
    harness
        .state
        .auth
        .register(email, password)
        .await
        .expect("registers");
    harness
        .users
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|user| user.email().as_str() == email)
        .expect("the account")
        .id()
}

#[tokio::test]
async fn the_catalog_lists_every_managed_resource() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let catalog = send(
        &app,
        Request::builder()
            .uri("/api/v1/permissions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(catalog.status(), StatusCode::OK);
    let document = json(catalog).await;
    let resources = document["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .map(|group| group["resource"].as_str().expect("a resource"))
        .collect::<Vec<_>>();
    for expected in ["node", "server", "role", "user", "organization"] {
        assert!(
            resources.contains(&expected),
            "missing {expected}: {resources:?}"
        );
    }
}

#[tokio::test]
async fn a_caller_without_the_permission_is_refused() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    account(&harness, "plain@example.com", "pw").await;
    let cookie = login(&app, "plain@example.com", "pw").await;

    for uri in ["/api/v1/permissions", "/api/v1/roles"] {
        let response = send(
            &app,
            Request::builder()
                .uri(uri)
                .header("cookie", &cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }

    let anonymous = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn creating_and_assigning_a_role_takes_effect() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let target = account(&harness, "target@example.com", "pw").await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"operators","permissions":["node list","node view"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let role = json(created).await;
    assert_eq!(role["name"], "operators");
    let role_id = role["id"].as_str().expect("an id").to_owned();

    assert!(
        !harness
            .state
            .access
            .has(target, Permission::NodeList)
            .await
            .expect("read")
    );

    let assigned = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/users/{target}/roles"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"role_id":"{role_id}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::NO_CONTENT);

    assert!(
        harness
            .state
            .access
            .has(target, Permission::NodeList)
            .await
            .expect("read")
    );
}

#[tokio::test]
async fn deleting_an_assigned_role_is_a_conflict() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let target = account(&harness, "target@example.com", "pw").await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"fragile","permissions":["node list"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    let role_id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let assigned = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/users/{target}/roles"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"role_id":"{role_id}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::NO_CONTENT);

    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/roles/{role_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_root_admin_role_is_protected_over_the_api() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let target = account(&harness, "target@example.com", "pw").await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let root_id = harness
        .roles
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|role| role.name() == "Root Admin")
        .expect("the seeded role")
        .id()
        .to_string();

    let renamed = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/roles/{root_id}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Superuser"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::FORBIDDEN);

    let deleted = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/roles/{root_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::FORBIDDEN);

    let assigned = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/users/{target}/roles"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"role_id":"{root_id}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_limited_admin_cannot_create_roles() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let limited = account(&harness, "limited@example.com", "pw").await;
    harness.grant(limited, Permission::RoleList).await;
    let cookie = login(&app, "limited@example.com", "pw").await;

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"nope","permissions":[]}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unknown_permission_is_refused() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"bogus","permissions":["fly to mars"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
