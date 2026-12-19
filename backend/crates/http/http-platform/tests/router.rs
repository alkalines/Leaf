//! Router tests for platform administration: API credentials, permission
//! checks, panel operations, maintenance mode, and update mode.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::Permission;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_platform::router())
        .layer(axum::middleware::from_fn_with_state(
            harness.state.clone(),
            http_core::maintenance_guard,
        ))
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

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder().method(method).uri(path)
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    auth: (&str, &str),
    body: Option<serde_json::Value>,
) -> Response {
    let mut builder = request(method, path)
        .header(auth.0, auth.1)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    if auth.0 == "authorization" {
        builder = builder.header("content-type", "application/json");
    }
    send(app, builder.body(body).expect("a valid request")).await
}

struct Fixture {
    harness: Harness,
    root: String,
    user: String,
    limited: String,
    limited_id: leaf_kernel::id::UserId,
}

async fn fixture() -> Fixture {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let root = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(root.id()).await;
    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let limited = harness
        .state
        .auth
        .register("limited@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        root: login(&app, "root@example.com", "pw").await,
        user: login(&app, "user@example.com", "pw").await,
        limited: login(&app, "limited@example.com", "pw").await,
        limited_id: limited.id(),
        harness,
    }
}

#[tokio::test]
async fn non_root_administrator_permissions_gate_platform_actions_and_root_bypasses() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let plan_body = |name: &str| {
        serde_json::json!({
            "name": name,
            "resources": {
                "cores": 1,
                "memory_mb": 1024,
                "disk_gb": 10,
                "bandwidth_gb": 1000
            }
        })
    };

    // A non-root administrator without the permission is refused.
    let blocked = call(
        &app,
        "POST",
        "/api/v1/plans/vps",
        ("cookie", &fixture.limited),
        Some(plan_body("blocked")),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.limited_id, Permission::PlanCreate)
        .await;

    // With plan create, the limited administrator may create plans but still
    // lacks email view.
    let plans = call(
        &app,
        "POST",
        "/api/v1/plans/vps",
        ("cookie", &fixture.limited),
        Some(plan_body("small")),
    )
    .await;
    assert_eq!(plans.status(), StatusCode::CREATED);

    let settings = call(
        &app,
        "GET",
        "/api/v1/email/settings",
        ("cookie", &fixture.limited),
        None,
    )
    .await;
    assert_eq!(settings.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.limited_id, Permission::EmailView)
        .await;
    let allowed = call(
        &app,
        "GET",
        "/api/v1/email/settings",
        ("cookie", &fixture.limited),
        None,
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::NOT_FOUND);

    // The root administrator bypasses permission checks.
    let root_plans = call(
        &app,
        "POST",
        "/api/v1/plans/vps",
        ("cookie", &fixture.root),
        Some(plan_body("root-small")),
    )
    .await;
    assert_eq!(root_plans.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn credential_secret_is_shown_once_and_editable_metadata_persists() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        "/api/v1/api-credentials",
        ("cookie", &fixture.user),
        Some(serde_json::json!({
            "scope": "end_user",
            "memo": "ci",
            "allowed_ips": ["203.0.113.0/24"],
            "logging": false
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let body = json(created).await;
    let secret = body["secret"]
        .as_str()
        .expect("secret shown once")
        .to_owned();
    assert_ne!(secret.len(), 0);
    assert_eq!(body["credential"]["memo"], "ci");
    assert_eq!(body["credential"]["logging"], false);
    assert_eq!(
        body["credential"]["allowed_ips"],
        serde_json::json!(["203.0.113.0/24"])
    );
    let id = body["credential"]["id"].as_str().expect("id");

    let listed = json(
        call(
            &app,
            "GET",
            "/api/v1/api-credentials?memo=ci&per_page=1&sort=memo&direction=desc",
            ("cookie", &fixture.user),
            None,
        )
        .await,
    )
    .await;
    let entries = listed["data"].as_array().expect("credentials");
    assert_eq!(entries.len(), 1);
    assert_eq!(listed["meta"]["per_page"], 1);
    assert_eq!(listed["meta"]["total"], 1);
    assert!(entries[0].get("secret").is_none());

    let invalid = call(
        &app,
        "PATCH",
        &format!("/api/v1/api-credentials/{id}"),
        ("cookie", &fixture.user),
        Some(serde_json::json!({ "allowed_ips": ["not-an-ip"] })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let edited = json(
        call(
            &app,
            "PATCH",
            &format!("/api/v1/api-credentials/{id}"),
            ("cookie", &fixture.user),
            Some(serde_json::json!({ "logging": true })),
        )
        .await,
    )
    .await;
    assert_eq!(edited["logging"], true);

    let revoked = call(
        &app,
        "DELETE",
        &format!("/api/v1/api-credentials/{id}"),
        ("cookie", &fixture.user),
        None,
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::OK);
    assert_eq!(json(revoked).await["revoked"], true);
}

#[tokio::test]
async fn administrator_credentials_require_permission_and_credentials_are_owner_scoped() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = call(
        &app,
        "POST",
        "/api/v1/api-credentials",
        ("cookie", &fixture.user),
        Some(serde_json::json!({ "scope": "admin" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.limited_id, Permission::ApiCredentialCreate)
        .await;
    let created = json(
        call(
            &app,
            "POST",
            "/api/v1/api-credentials",
            ("cookie", &fixture.limited),
            Some(serde_json::json!({ "scope": "admin" })),
        )
        .await,
    )
    .await;
    assert_eq!(created["credential"]["scope"], "admin");
    let id = created["credential"]["id"].as_str().expect("id");

    // Another account cannot edit or revoke a credential it does not own.
    let foreign_edit = call(
        &app,
        "PATCH",
        &format!("/api/v1/api-credentials/{id}"),
        ("cookie", &fixture.user),
        Some(serde_json::json!({ "memo": "hijacked" })),
    )
    .await;
    assert_eq!(foreign_edit.status(), StatusCode::NOT_FOUND);
    let foreign_revoke = call(
        &app,
        "DELETE",
        &format!("/api/v1/api-credentials/{id}"),
        ("cookie", &fixture.user),
        None,
    )
    .await;
    assert_eq!(foreign_revoke.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn maintenance_blocks_user_writes_with_503_while_admins_continue() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let enabled = call(
        &app,
        "PUT",
        "/api/v1/panel/maintenance",
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);
    let operations = json(enabled).await;
    assert_eq!(operations["maintenance"], true);

    let user_write = call(
        &app,
        "POST",
        "/api/v1/api-credentials",
        ("cookie", &fixture.user),
        Some(serde_json::json!({ "scope": "end_user" })),
    )
    .await;
    assert_eq!(user_write.status(), StatusCode::SERVICE_UNAVAILABLE);

    let admin_write = call(
        &app,
        "PUT",
        "/api/v1/panel/maintenance",
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "enabled": false })),
    )
    .await;
    assert_eq!(admin_write.status(), StatusCode::OK);

    let read = call(
        &app,
        "GET",
        "/api/v1/api-credentials",
        ("cookie", &fixture.user),
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_running_update_refuses_configuration_writes_with_409() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let running = call(
        &app,
        "PUT",
        "/api/v1/panel/update",
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "running": true })),
    )
    .await;
    assert_eq!(running.status(), StatusCode::OK);
    assert_eq!(json(running).await["update_running"], true);

    let admin_write = call(
        &app,
        "PUT",
        "/api/v1/panel/maintenance",
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(admin_write.status(), StatusCode::CONFLICT);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers every platform collection list endpoint"
)]
async fn platform_collections_page_filter_and_sort_with_meta() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let auth = ("cookie", fixture.root.as_str());

    let created = call(
        &app,
        "POST",
        "/api/v1/notices",
        auth,
        Some(serde_json::json!({ "title": "Alpha", "body": "Body" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let notices = json(
        call(
            &app,
            "GET",
            "/api/v1/notices?title=alpha&per_page=1&sort=title&direction=desc",
            auth,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(notices["data"].as_array().expect("a page").len(), 1);
    assert_eq!(notices["data"][0]["title"], "Alpha");
    assert_eq!(notices["meta"]["total"], 1);

    let created = call(
        &app,
        "POST",
        "/api/v1/email/templates",
        auth,
        Some(serde_json::json!({
            "kind": "server_created",
            "subject": "Hi",
            "body": "Body"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let templates = json(
        call(
            &app,
            "GET",
            "/api/v1/email/templates?kind=server_created&per_page=1&sort=kind",
            auth,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(templates["data"].as_array().expect("a page").len(), 1);
    assert_eq!(templates["meta"]["total"], 1);

    let created = call(
        &app,
        "POST",
        "/api/v1/hooks",
        auth,
        Some(serde_json::json!({
            "point": "server_create",
            "extension": "audit",
            "priority": 5
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let hooks = json(
        call(
            &app,
            "GET",
            "/api/v1/hooks?point=server_create&extension=audit&per_page=1&sort=priority",
            auth,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(hooks["data"].as_array().expect("a page").len(), 1);
    assert_eq!(hooks["data"][0]["extension"], "audit");
    assert_eq!(hooks["meta"]["total"], 1);

    let created = call(
        &app,
        "POST",
        "/api/v1/imports",
        auth,
        Some(serde_json::json!({
            "platform": "proxmox",
            "address": "10.0.0.1"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let imports = json(
        call(
            &app,
            "GET",
            "/api/v1/imports?platform=proxmox&per_page=1&sort=platform",
            auth,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(imports["data"].as_array().expect("a page").len(), 1);
    assert_eq!(imports["meta"]["total"], 1);

    let passthrough = json(
        call(
            &app,
            "GET",
            "/api/v1/passthrough?kind=gpu&per_page=1&sort=kind",
            auth,
            None,
        )
        .await,
    )
    .await;
    assert_eq!(passthrough["data"].as_array().expect("a page").len(), 0);
    assert_eq!(passthrough["meta"]["total"], 0);

    for (path, list_path) in [
        (
            "/api/v1/node-groups",
            "/api/v1/node-groups?name=alpha&per_page=1&sort=name",
        ),
        (
            "/api/v1/server-groups",
            "/api/v1/server-groups?name=alpha&per_page=1&sort=name",
        ),
    ] {
        let created = call(
            &app,
            "POST",
            path,
            auth,
            Some(serde_json::json!({ "name": "Alpha" })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let listed = json(call(&app, "GET", list_path, auth, None).await).await;
        assert_eq!(listed["data"].as_array().expect("a page").len(), 1);
        assert_eq!(listed["data"][0]["name"], "Alpha");
        assert_eq!(listed["meta"]["total"], 1);
    }
}
async fn notice_titles(app: &Router, cookie: &str) -> Vec<String> {
    let response = call(app, "GET", "/api/v1/notices", ("cookie", cookie), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    json(response)
        .await
        .get("data")
        .and_then(|data| data.as_array())
        .expect("a page")
        .iter()
        .map(|notice| notice["title"].as_str().expect("a title").to_owned())
        .collect()
}

#[tokio::test]
async fn notices_reach_addressed_users_and_dismissal_is_per_user() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let root_account = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(root_account.id()).await;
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
    harness
        .state
        .auth
        .register("other@example.com", "pw")
        .await
        .expect("registers");
    let root = login(&app, "root@example.com", "pw").await;
    let first_cookie = login(&app, "first@example.com", "pw").await;
    let second_cookie = login(&app, "second@example.com", "pw").await;
    let other_cookie = login(&app, "other@example.com", "pw").await;

    let created = call(
        &app,
        "POST",
        "/api/v1/notices",
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Selected",
            "body": "Only for two",
            "audience": "users",
            "users": [first.id().to_string(), second.id().to_string()]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    assert_eq!(notice_titles(&app, &first_cookie).await, ["Selected"]);
    assert_eq!(notice_titles(&app, &second_cookie).await, ["Selected"]);
    assert_eq!(
        notice_titles(&app, &other_cookie).await,
        Vec::<String>::new()
    );
    assert_eq!(notice_titles(&app, &root).await, Vec::<String>::new());

    let admins = call(
        &app,
        "POST",
        "/api/v1/notices",
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Admins only",
            "body": "Staff update",
            "audience": "admins"
        })),
    )
    .await;
    assert_eq!(admins.status(), StatusCode::CREATED);
    assert_eq!(notice_titles(&app, &root).await, ["Admins only"]);
    assert_eq!(notice_titles(&app, &first_cookie).await, ["Selected"]);

    let dismissed = call(
        &app,
        "POST",
        &format!("/api/v1/notices/{id}/dismiss"),
        ("cookie", &first_cookie),
        None,
    )
    .await;
    assert_eq!(dismissed.status(), StatusCode::OK);
    assert_eq!(
        notice_titles(&app, &first_cookie).await,
        Vec::<String>::new()
    );
    assert_eq!(notice_titles(&app, &second_cookie).await, ["Selected"]);

    let deleted = call(
        &app,
        "DELETE",
        &format!("/api/v1/notices/{id}"),
        ("cookie", &root),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        notice_titles(&app, &second_cookie).await,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn editing_a_notice_updates_what_addressed_users_see() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let root_account = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(root_account.id()).await;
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
    let root = login(&app, "root@example.com", "pw").await;
    let first_cookie = login(&app, "first@example.com", "pw").await;
    let second_cookie = login(&app, "second@example.com", "pw").await;

    let created = call(
        &app,
        "POST",
        "/api/v1/notices",
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Old title",
            "body": "Old body",
            "audience": "users",
            "users": [first.id().to_string()]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let id = created["id"].as_str().expect("an id").to_owned();
    assert_eq!(created["audience"], "users");
    assert_eq!(
        created["users"],
        serde_json::json!([first.id().to_string()])
    );
    assert_eq!(notice_titles(&app, &first_cookie).await, ["Old title"]);
    assert_eq!(
        notice_titles(&app, &second_cookie).await,
        Vec::<String>::new()
    );

    let updated = call(
        &app,
        "PATCH",
        &format!("/api/v1/notices/{id}"),
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "New title",
            "body": "New body",
            "audience": "users",
            "users": [second.id().to_string()]
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["title"], "New title");
    assert_eq!(updated["body"], "New body");
    assert_eq!(updated["audience"], "users");
    assert_eq!(
        updated["users"],
        serde_json::json!([second.id().to_string()])
    );
    assert_eq!(
        notice_titles(&app, &first_cookie).await,
        Vec::<String>::new()
    );
    assert_eq!(notice_titles(&app, &second_cookie).await, ["New title"]);

    let for_everyone = call(
        &app,
        "PATCH",
        &format!("/api/v1/notices/{id}"),
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Everyone",
            "body": "For all",
            "audience": "all"
        })),
    )
    .await;
    assert_eq!(for_everyone.status(), StatusCode::OK);
    assert_eq!(notice_titles(&app, &first_cookie).await, ["Everyone"]);
}

#[tokio::test]
async fn editing_a_notice_requires_admin_and_valid_fields() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let root_account = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(root_account.id()).await;
    harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    let root = login(&app, "root@example.com", "pw").await;
    let member_cookie = login(&app, "member@example.com", "pw").await;

    let created = call(
        &app,
        "POST",
        "/api/v1/notices",
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Original",
            "body": "Body"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let refused = call(
        &app,
        "PATCH",
        &format!("/api/v1/notices/{id}"),
        ("cookie", &member_cookie),
        Some(serde_json::json!({
            "title": "Hijack",
            "body": "Body"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let invalid = call(
        &app,
        "PATCH",
        &format!("/api/v1/notices/{id}"),
        ("cookie", &root),
        Some(serde_json::json!({
            "title": " ",
            "body": "Body"
        })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let missing = call(
        &app,
        "PATCH",
        "/api/v1/notices/00000000-0000-4000-8000-000000000000",
        ("cookie", &root),
        Some(serde_json::json!({
            "title": "Title",
            "body": "Body"
        })),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
