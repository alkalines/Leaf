//! Router tests: organizations, members, invitations, active organization,
//! and the admin organization endpoints.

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

async fn create_org(app: &Router, cookie: &str, name: &str, slug: &str) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/organizations")
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"name":"{name}","slug":"{slug}"}}"#
            )))
            .expect("a valid request"),
    )
    .await
}

#[tokio::test]
async fn a_user_creates_an_organization_and_becomes_its_owner() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let created = create_org(&app, &cookie, "Acme", "Acme").await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let organization = json(created).await;
    assert_eq!(organization["slug"], "acme", "the slug is canonical");
    assert_eq!(organization["name"], "Acme");
    let id = organization["id"].as_str().expect("an id").to_owned();

    let members = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/organizations/{id}/members"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(members.status(), StatusCode::OK);
    let page = json(members).await;
    assert_eq!(page["data"][0]["role"], "owner");
}

#[tokio::test]
async fn a_duplicate_slug_is_409() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;
    assert_eq!(
        create_org(&app, &cookie, "Acme", "acme").await.status(),
        StatusCode::CREATED
    );

    let duplicate = create_org(&app, &cookie, "Acme Two", "acme").await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn an_owner_invites_an_email_and_the_invited_user_accepts() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let member_cookie = login(&app, "member@example.com", "pw").await;

    let created = create_org(&app, &owner_cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let invited = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{id}/invitations"))
            .header("cookie", &owner_cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","role":"member"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(invited.status(), StatusCode::CREATED);
    let invitation = json(invited).await;
    let invitation_id = invitation["id"].as_str().expect("an id").to_owned();

    let mine = send(
        &app,
        Request::builder()
            .uri("/api/v1/invitations")
            .header("cookie", &member_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(mine.status(), StatusCode::OK);
    assert_eq!(json(mine).await["meta"]["total"], 1);

    let accepted = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/invitations/{invitation_id}/acceptance"))
            .header("cookie", &member_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);

    let members = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/organizations/{id}/members"))
            .header("cookie", &member_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let page = json(members).await;
    assert_eq!(page["meta"]["total"], 2, "{page}");
}

#[tokio::test]
async fn inviting_an_existing_member_is_409() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;
    let created = create_org(&app, &cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let invited = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{id}/invitations"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"owner@example.com","role":"member"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(invited.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_member_cannot_escalate_to_owner() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let member = harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let member_cookie = login(&app, "member@example.com", "pw").await;
    let created = create_org(&app, &owner_cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{id}/members"))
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

    let escalation = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/organizations/{id}/members/{}",
                member.id()
            ))
            .header("cookie", &member_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"role":"owner"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(escalation.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_owner_removes_a_member() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let member = harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let created = create_org(&app, &owner_cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/organizations/{id}/members"))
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

    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/organizations/{id}/members/{}",
                member.id()
            ))
            .header("cookie", &owner_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let error = harness
        .state
        .organizations
        .list_members(member.id(), id.parse().expect("an org id"))
        .await
        .expect_err("no longer a member");
    assert!(matches!(error, leaf_kernel::error::DomainError::Forbidden));
}

#[tokio::test]
async fn the_active_organization_persists_and_requires_membership() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness
        .state
        .auth
        .register("outsider@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let outsider_cookie = login(&app, "outsider@example.com", "pw").await;
    let created = create_org(&app, &owner_cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let selected = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/organizations/active")
            .header("cookie", &owner_cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"organization_id":"{id}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(selected.status(), StatusCode::NO_CONTENT);

    let active = send(
        &app,
        Request::builder()
            .uri("/api/v1/organizations/active")
            .header("cookie", &owner_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(json(active).await["organization_id"], id);

    let refused = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/organizations/active")
            .header("cookie", &outsider_cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"organization_id":"{id}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let cleared = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/organizations/active")
            .header("cookie", &owner_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::NO_CONTENT);
    let active = send(
        &app,
        Request::builder()
            .uri("/api/v1/organizations/active")
            .header("cookie", &owner_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert!(json(active).await["organization_id"].is_null());
}

#[tokio::test]
async fn an_administrator_lists_every_organization_and_deletes_one() {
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
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let created = create_org(&app, &owner_cookie, "Acme", "acme").await;
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/admin/organizations")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    assert_eq!(json(listed).await["meta"]["total"], 1);

    let plain_listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/admin/organizations")
            .header("cookie", &owner_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(plain_listed.status(), StatusCode::FORBIDDEN);

    let deleted = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/admin/organizations/{id}"))
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(
        harness
            .state
            .organizations
            .get(id.parse().expect("an org id"))
            .await
            .is_err()
    );
}
