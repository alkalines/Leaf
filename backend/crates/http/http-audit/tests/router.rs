use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Permission, Role, RoleRepository as _};
use domain_api_keys::KeyOwner;
use domain_audit::{Actor, AuditEvent, AuditOutcome, AuditSubject, AuthMethod};
use domain_organizations::MemberRole;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, OrganizationId, RoleId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_audit::router())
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

async fn register(harness: &Harness, email: &str) -> UserId {
    harness
        .state
        .auth
        .register(email, "pw")
        .await
        .expect("registers")
        .id()
}

async fn call(app: &Router, method: &str, cookie: &str, path: &str) -> Response {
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

async fn call_bearer(app: &Router, method: &str, token: &str, path: &str) -> Response {
    send(
        app,
        Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await
}

fn actor(user_id: UserId, label: &str, ip: &str) -> domain_audit::AuditContext {
    domain_audit::AuditContext::from_actor(Actor::user(user_id, label, None, AuthMethod::Session))
        .with_client(Some(ip.to_owned()), Some("browser/1".to_owned()))
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

async fn seed(
    harness: &Harness,
    event: AuditEvent,
    context: &domain_audit::AuditContext,
    organization: Option<OrganizationId>,
    node: Option<NodeId>,
    second: i64,
) -> domain_audit::AuditEntry {
    let mut draft = context
        .draft(event, at(second))
        .with_outcome(AuditOutcome::Success)
        .with_subject(AuditSubject::user(
            context.user_id().expect("user context"),
            None,
        ));
    if let Some(organization) = organization {
        draft = draft.with_organization(organization);
    }
    if let Some(node) = node {
        draft = draft.with_node(node);
    }
    harness
        .state
        .audit
        .record(&draft)
        .await
        .expect("audit recorded")
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one router test covers filters, paging, cache headers, and scope together"
)]
async fn admin_lists_filters_paginates_and_never_caches() {
    let harness = Harness::new(NodeId::new());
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
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let owner_cookie = login(&app, "owner@example.com", "pw").await;

    let admin_context = actor(admin.id(), "admin@example.com", "203.0.113.1");
    let owner_context = actor(owner.id(), "owner@example.com", "203.0.113.2");
    seed(
        &harness,
        AuditEvent::ServerCreated,
        &admin_context,
        None,
        Some(NodeId::new()),
        10,
    )
    .await;
    seed(
        &harness,
        AuditEvent::ServerUpdated,
        &owner_context,
        None,
        Some(NodeId::new()),
        20,
    )
    .await;
    seed(
        &harness,
        AuditEvent::ServerDeleted,
        &admin_context,
        None,
        Some(NodeId::new()),
        30,
    )
    .await;

    let listed = call(&app, "GET", &admin_cookie, "/api/v1/logs?category=server").await;
    assert_eq!(listed.status(), StatusCode::OK);
    assert_eq!(
        listed
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = json(listed).await;
    let entries = body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["event"], "server.deleted");
    assert_eq!(entries[0]["actor"]["label"], "admin@example.com");

    let filtered = json(
        call(
            &app,
            "GET",
            &admin_cookie,
            "/api/v1/logs?category=server&event=server.updated",
        )
        .await,
    )
    .await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["event"], "server.updated");

    let first_page = json(
        call(
            &app,
            "GET",
            &admin_cookie,
            "/api/v1/logs?category=server&limit=2",
        )
        .await,
    )
    .await;
    assert_eq!(first_page["data"].as_array().expect("a page").len(), 2);
    let cursor = first_page["meta"]["next_cursor"]
        .as_u64()
        .expect("a cursor");
    let next_page = json(
        call(
            &app,
            "GET",
            &admin_cookie,
            &format!("/api/v1/logs?category=server&limit=2&cursor={cursor}"),
        )
        .await,
    )
    .await;
    assert_eq!(next_page["data"].as_array().expect("a page").len(), 1);
    assert!(next_page["meta"]["next_cursor"].is_null());

    let page_two = json(
        call(
            &app,
            "GET",
            &admin_cookie,
            "/api/v1/logs?category=server&page=2&per_page=2",
        )
        .await,
    )
    .await;
    assert_eq!(page_two["data"].as_array().expect("a page").len(), 1);
    assert_eq!(page_two["meta"]["total"], 3);

    let searched = json(
        call(
            &app,
            "GET",
            &admin_cookie,
            "/api/v1/logs?category=server&search=updated",
        )
        .await,
    )
    .await;
    assert_eq!(searched["data"].as_array().expect("a page").len(), 1);
    assert_eq!(searched["data"][0]["event"], "server.updated");

    let refused = call(&app, "GET", &owner_cookie, "/api/v1/logs").await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let deleted = call(&app, "DELETE", &admin_cookie, "/api/v1/logs").await;
    assert_eq!(deleted.status(), StatusCode::METHOD_NOT_ALLOWED);

    let bad_filter = call(&app, "GET", &admin_cookie, "/api/v1/logs?event=unknown").await;
    assert_eq!(bad_filter.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn node_restricted_administrator_sees_only_allowed_nodes() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    let allowed_node = NodeId::new();
    let other_node = NodeId::new();
    let role = Role::new(
        RoleId::new(),
        "node-auditor",
        BTreeSet::from([Permission::LogList]),
        Some(BTreeSet::from([allowed_node])),
    )
    .expect("valid role");
    harness.roles.create(&role).await.expect("role stored");
    harness
        .roles
        .assign(user.id(), role.id())
        .await
        .expect("role assigned");
    let cookie = login(&app, "restricted@example.com", "pw").await;

    let context = actor(user.id(), "restricted@example.com", "203.0.113.3");
    let allowed = seed(
        &harness,
        AuditEvent::ServerCreated,
        &context,
        None,
        Some(allowed_node),
        10,
    )
    .await;
    seed(
        &harness,
        AuditEvent::ServerCreated,
        &context,
        None,
        Some(other_node),
        20,
    )
    .await;

    let body = json(call(&app, "GET", &cookie, "/api/v1/logs").await).await;
    let entries = body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], allowed.id().to_string());
}

#[tokio::test]
async fn organization_audit_scopes_owner_member_and_outsider() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let owner = harness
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
    let _outsider = harness
        .state
        .auth
        .register("outsider@example.com", "pw")
        .await
        .expect("registers");
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let member_cookie = login(&app, "member@example.com", "pw").await;
    let outsider_cookie = login(&app, "outsider@example.com", "pw").await;

    let organization = harness
        .state
        .organizations
        .create(owner.id(), "acme", "Acme", None)
        .await
        .expect("organization created");
    harness
        .state
        .organizations
        .add_member(
            owner.id(),
            organization.id(),
            member.id(),
            MemberRole::Member,
        )
        .await
        .expect("member added");

    let owner_context = actor(owner.id(), "owner@example.com", "203.0.113.1");
    let member_context = actor(member.id(), "member@example.com", "203.0.113.2");
    let owner_entry = seed(
        &harness,
        AuditEvent::OrganizationUpdated,
        &owner_context,
        Some(organization.id()),
        None,
        10,
    )
    .await;
    let member_entry = seed(
        &harness,
        AuditEvent::OrganizationMemberAdded,
        &member_context,
        Some(organization.id()),
        None,
        20,
    )
    .await;

    let path = format!("/api/v1/organizations/{}/audit-logs", organization.id());
    let owner_response = call(&app, "GET", &owner_cookie, &path).await;
    assert_eq!(owner_response.status(), StatusCode::OK);
    assert_eq!(
        owner_response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let owner_body = json(owner_response).await;
    let owner_entries = owner_body["data"].as_array().expect("a page");
    assert!(
        owner_entries
            .iter()
            .any(|entry| entry["id"] == owner_entry.id().to_string())
    );
    assert!(
        owner_entries
            .iter()
            .any(|entry| entry["id"] == member_entry.id().to_string())
    );

    let member_body = json(call(&app, "GET", &member_cookie, &path).await).await;
    let entries = member_body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], member_entry.id().to_string());
    assert_eq!(entries[0]["ip"], "203.0.113.2");
    assert!(entries[0].get("actor").is_some());
    assert_eq!(entries[0]["actor"]["label"], "member@example.com");

    let outsider_response = call(&app, "GET", &outsider_cookie, &path).await;
    assert_eq!(outsider_response.status(), StatusCode::NOT_FOUND);

    let other_organization = OrganizationId::new();
    let cross_path = format!(
        "/api/v1/organizations/{}/audit-logs?organization_id={other_organization}",
        organization.id()
    );
    let cross = call(&app, "GET", &owner_cookie, &cross_path).await;
    assert_eq!(cross.status(), StatusCode::NOT_FOUND);
    assert_eq!(owner_entry.organization_id(), Some(organization.id()));
}

#[tokio::test]
async fn entry_detail_requires_log_view() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let reader = harness
        .state
        .auth
        .register("reader@example.com", "pw")
        .await
        .expect("registers");
    harness.grant(reader.id(), Permission::LogList).await;
    let cookie = login(&app, "reader@example.com", "pw").await;
    let entry = seed(
        &harness,
        AuditEvent::ServerUpdated,
        &actor(reader.id(), "reader@example.com", "203.0.113.4"),
        None,
        None,
        10,
    )
    .await;
    let path = format!("/api/v1/logs/{}", entry.id());

    let refused = call(&app, "GET", &cookie, &path).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    harness.grant(reader.id(), Permission::LogView).await;
    let cookie = login(&app, "reader@example.com", "pw").await;
    let allowed = call(&app, "GET", &cookie, &path).await;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(
        allowed
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = json(allowed).await;
    assert_eq!(body["id"], entry.id().to_string());
    assert_eq!(body["actor"]["kind"], "user");
}

#[tokio::test]
async fn organization_token_is_confined_and_integrity_requires_log_list() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(owner.id()).await;
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let organization = harness
        .state
        .organizations
        .create(owner.id(), "acme", "Acme", None)
        .await
        .expect("organization created");
    let other = harness
        .state
        .organizations
        .create(owner.id(), "other", "Other", None)
        .await
        .expect("other organization created");

    let context = actor(owner.id(), "owner@example.com", "203.0.113.5");
    seed(
        &harness,
        AuditEvent::OrganizationUpdated,
        &context,
        Some(organization.id()),
        None,
        10,
    )
    .await;

    let (_, secret) = harness
        .state
        .api_keys
        .as_ref()
        .expect("api keys enabled")
        .create(
            owner.id(),
            KeyOwner::Organization(organization.id()),
            "audit-token",
            BTreeSet::from([Permission::LogList]),
            None,
            Vec::new(),
        )
        .await
        .expect("key created");

    let allowed = call_bearer(
        &app,
        "GET",
        &secret,
        &format!(
            "/api/v1/organizations/{}/audit-logs?event=organization.updated",
            organization.id()
        ),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let body = json(allowed).await;
    assert_eq!(body["data"].as_array().expect("a page").len(), 1);

    let refused = call_bearer(
        &app,
        "GET",
        &secret,
        &format!("/api/v1/organizations/{}/audit-logs", other.id()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);

    let global = call_bearer(
        &app,
        "GET",
        &secret,
        "/api/v1/logs?event=organization.updated",
    )
    .await;
    assert_eq!(global.status(), StatusCode::OK);
    let body = json(global).await;
    assert_eq!(body["data"].as_array().expect("a page").len(), 1);

    let integrity = call_bearer(&app, "GET", &secret, "/api/v1/logs/integrity").await;
    assert_eq!(integrity.status(), StatusCode::FORBIDDEN);

    let admin_integrity = call(&app, "GET", &owner_cookie, "/api/v1/logs/integrity").await;
    assert_eq!(admin_integrity.status(), StatusCode::OK);
    let report = json(admin_integrity).await;
    assert_eq!(report["valid"], true);

    let owner_denied = call(&app, "GET", &owner_cookie, "/api/v1/logs/integrity").await;
    assert_eq!(owner_denied.status(), StatusCode::OK);
}

#[tokio::test]
async fn self_feed_returns_only_own_entries() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let first = harness
        .state
        .auth
        .register("first@example.com", "pw")
        .await
        .expect("registers");
    let second = harness
        .state
        .auth
        .register("second@example.com", "pw")
        .await
        .expect("registers");
    let first_cookie = login(&app, "first@example.com", "pw").await;
    let first_context = actor(first.id(), "first@example.com", "203.0.113.1");
    let second_context = actor(second.id(), "second@example.com", "203.0.113.2");
    let own = seed(
        &harness,
        AuditEvent::ServerUpdated,
        &first_context,
        None,
        None,
        10,
    )
    .await;
    seed(
        &harness,
        AuditEvent::SecurityLoginSucceeded,
        &second_context,
        None,
        None,
        20,
    )
    .await;

    let response = call(
        &app,
        "GET",
        &first_cookie,
        "/api/v1/me/audit-logs?event=server.updated",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = json(response).await;
    let entries = body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], own.id().to_string());
    assert_eq!(entries[0]["ip"], "203.0.113.1");
}

async fn seed_server(harness: &Harness, owner: UserId, name: &str) -> Server {
    let spec = ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    let server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        NodeId::new(),
        name.to_owned(),
        ServerKind::Vm,
        spec,
    )
    .expect("a valid server");
    harness.servers.create(&server).await.expect("stored");
    server
}

async fn seed_server_entry(
    harness: &Harness,
    event: AuditEvent,
    context: &domain_audit::AuditContext,
    server: ServerId,
    second: i64,
) -> domain_audit::AuditEntry {
    let draft = context
        .draft(event, at(second))
        .with_outcome(AuditOutcome::Success)
        .with_server(server)
        .with_subject(AuditSubject::server(server, None));
    harness
        .state
        .audit
        .record(&draft)
        .await
        .expect("audit recorded")
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers server scoping, administrator redaction, and admin viewing together"
)]
async fn server_feed_scopes_to_the_server_and_redacts_restricted_actors() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let owner = register(&harness, "owner@example.com").await;
    let other = register(&harness, "other@example.com").await;
    let admin = register(&harness, "admin@example.com").await;
    harness.grant_root_admin(admin).await;
    register(&harness, "stranger@example.com").await;
    let server = seed_server(&harness, owner, "web").await;
    let other_server = seed_server(&harness, other, "other").await;
    let owner_context = actor(owner, "owner@example.com", "203.0.113.1");
    let other_context = actor(other, "other@example.com", "203.0.113.2");
    let admin_context = actor(admin, "admin@example.com", "203.0.113.3");
    let own = seed_server_entry(
        &harness,
        AuditEvent::ServerPowerRequested,
        &owner_context,
        server.id(),
        10,
    )
    .await;
    let foreign = seed_server_entry(
        &harness,
        AuditEvent::ServerPowerRequested,
        &other_context,
        other_server.id(),
        20,
    )
    .await;
    let other_on_server = seed_server_entry(
        &harness,
        AuditEvent::ServerUpdated,
        &other_context,
        server.id(),
        30,
    )
    .await;
    let admin_on_server = seed_server_entry(
        &harness,
        AuditEvent::AdminServerLimitsUpdated,
        &admin_context,
        server.id(),
        40,
    )
    .await;
    let owner_cookie = login(&app, "owner@example.com", "pw").await;
    let path = format!(
        "/api/v1/servers/{}/audit-logs?server_id={}",
        server.id(),
        other_server.id()
    );
    let response = call(&app, "GET", &owner_cookie, &path).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = json(response).await;
    let entries = body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["id"], admin_on_server.id().to_string());
    assert_eq!(entries[1]["id"], other_on_server.id().to_string());
    assert_eq!(entries[2]["id"], own.id().to_string());
    assert!(
        entries
            .iter()
            .all(|entry| entry["id"] != foreign.id().to_string())
    );
    assert_eq!(entries[2]["ip"], "203.0.113.1");
    assert_eq!(entries[0]["ip"], "203.0.113.3");
    assert_eq!(entries[1]["ip"], "203.0.113.2");

    harness
        .state
        .activity_hide_admin
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let response = call(&app, "GET", &owner_cookie, &path).await;
    let body = json(response).await;
    let entries = body["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["id"], admin_on_server.id().to_string());
    assert_eq!(entries[0]["ip"], serde_json::Value::Null);
    assert_eq!(entries[1]["id"], other_on_server.id().to_string());
    assert_eq!(entries[1]["ip"], serde_json::Value::Null);
    assert_eq!(entries[2]["id"], own.id().to_string());
    assert_eq!(entries[2]["ip"], "203.0.113.1");

    let stranger_cookie = login(&app, "stranger@example.com", "pw").await;
    let response = call(
        &app,
        "GET",
        &stranger_cookie,
        &format!("/api/v1/servers/{}/audit-logs", server.id()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let response = call(
        &app,
        "GET",
        &admin_cookie,
        &format!("/api/v1/servers/{}/audit-logs", server.id()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["data"][0]["ip"], "203.0.113.3");
    harness
        .state
        .activity_hide_admin
        .store(false, std::sync::atomic::Ordering::Relaxed);
}
