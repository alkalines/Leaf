//! Router tests for platform administration: ACLs, API credentials, panel
//! operations, maintenance mode, and bearer authentication.

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Role, RoleId, RoleRepository};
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

async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"email":"{email}","password":"{password}"}}"#);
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
    harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    let user = harness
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
    // A non-root administrator: holds a role permission but is not the root
    // administrator, so ACLs narrow what they may do.
    let role = Role::new(
        RoleId::new(),
        "viewer".to_owned(),
        ["list role".parse().expect("known permission")]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        BTreeSet::new(),
    )
    .expect("valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign_roles(limited.id(), &[role.id()])
        .await
        .expect("assigned");
    let _ = user;
    Fixture {
        root: login(&app, "root@example.com", "pw").await,
        user: login(&app, "user@example.com", "pw").await,
        limited: login(&app, "limited@example.com", "pw").await,
        limited_id: limited.id(),
        harness,
    }
}

#[tokio::test]
async fn acls_are_created_listed_edited_and_refuse_duplicates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        "/api/v1/acls",
        ("cookie", &fixture.root),
        Some(serde_json::json!({
            "name": "media-admin",
            "resources": ["servers", "monitoring"]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let acl = json(created).await;
    assert_eq!(acl["name"], "media-admin");
    let acl_id = acl["id"].as_str().expect("acl id");

    let duplicate = call(
        &app,
        "POST",
        "/api/v1/acls",
        ("cookie", &fixture.root),
        Some(serde_json::json!({
            "name": "media-admin",
            "resources": ["servers"]
        })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let edited = call(
        &app,
        "PATCH",
        &format!("/api/v1/acls/{acl_id}"),
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "resources": ["storage", "api_credentials"] })),
    )
    .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let acl = json(edited).await;
    assert_eq!(
        acl["resources"],
        serde_json::json!(["storage", "api_credentials"])
    );

    let non_root = call(
        &app,
        "POST",
        "/api/v1/acls",
        ("cookie", &fixture.limited),
        Some(serde_json::json!({ "name": "other", "resources": [] })),
    )
    .await;
    assert_eq!(non_root.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_assigned_acl_narrows_a_non_root_administrator_and_root_bypasses() {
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

    // Without an assigned ACL, a non-root administrator holds no grants.
    let no_acl = call(
        &app,
        "POST",
        "/api/v1/plans/vps",
        ("cookie", &fixture.limited),
        Some(plan_body("blocked")),
    )
    .await;
    assert_eq!(no_acl.status(), StatusCode::FORBIDDEN);

    let created = json(
        call(
            &app,
            "POST",
            "/api/v1/acls",
            ("cookie", &fixture.root),
            Some(serde_json::json!({
                "name": "plans-only",
                "resources": ["plans"]
            })),
        )
        .await,
    )
    .await;
    let acl_id = created["id"].as_str().expect("acl id");
    let assigned = call(
        &app,
        "POST",
        &format!("/api/v1/acls/{acl_id}/assign"),
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "account_id": fixture.limited_id.to_string() })),
    )
    .await;
    assert_eq!(assigned.status(), StatusCode::OK);

    let in_use = call(
        &app,
        "DELETE",
        &format!("/api/v1/acls/{acl_id}"),
        ("cookie", &fixture.root),
        None,
    )
    .await;
    assert_eq!(in_use.status(), StatusCode::CONFLICT);

    // The limited admin may manage plans but not settings.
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

    // The root administrator bypasses the ACL.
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
async fn grants_endpoint_lists_the_current_account_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let grants = json(
        call(
            &app,
            "GET",
            "/api/v1/acl/me",
            ("cookie", &fixture.root),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(grants["admin"], true);
    let resources = grants["resources"].as_array().expect("a resource list");
    assert!(resources.iter().any(|value| value == "settings"));
    assert!(resources.iter().any(|value| value == "storage"));

    // A regular account has no administrative resources.
    let plain = json(
        call(
            &app,
            "GET",
            "/api/v1/acl/me",
            ("cookie", &fixture.user),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(plain["admin"], false);
    assert_eq!(plain["resources"], serde_json::json!([]));

    // A non-root administrator without an assigned ACL holds no grants.
    let bare = json(
        call(
            &app,
            "GET",
            "/api/v1/acl/me",
            ("cookie", &fixture.limited),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(bare["admin"], true);
    assert_eq!(bare["resources"], serde_json::json!([]));

    // An assigned ACL narrows the resources the grants read reports, matching
    // what the authorize check allows.
    let created = json(
        call(
            &app,
            "POST",
            "/api/v1/acls",
            ("cookie", &fixture.root),
            Some(serde_json::json!({
                "name": "storage-only",
                "resources": ["storage"]
            })),
        )
        .await,
    )
    .await;
    let acl_id = created["id"].as_str().expect("acl id");
    call(
        &app,
        "POST",
        &format!("/api/v1/acls/{acl_id}/assign"),
        ("cookie", &fixture.root),
        Some(serde_json::json!({ "account_id": fixture.limited_id.to_string() })),
    )
    .await;
    let narrowed = json(
        call(
            &app,
            "GET",
            "/api/v1/acl/me",
            ("cookie", &fixture.limited),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(narrowed["admin"], true);
    assert_eq!(narrowed["resources"], serde_json::json!(["storage"]));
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
            "/api/v1/api-credentials",
            ("cookie", &fixture.user),
            None,
        )
        .await,
    )
    .await;
    let entries = listed.as_array().expect("credentials");
    assert_eq!(entries.len(), 1);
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
async fn bearer_credentials_act_as_owner_and_refuse_invalid_or_unlisted_calls() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = json(
        call(
            &app,
            "POST",
            "/api/v1/api-credentials",
            ("cookie", &fixture.user),
            Some(serde_json::json!({ "scope": "end_user", "logging": true })),
        )
        .await,
    )
    .await;
    let key_id = created["credential"]["key_id"]
        .as_str()
        .expect("key id")
        .to_owned();
    let secret = created["secret"].as_str().expect("secret").to_owned();
    let bearer = format!("Bearer {key_id}:{secret}");

    let response = call(
        &app,
        "GET",
        "/api/v1/api-credentials",
        ("authorization", &bearer),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = json(response).await;
    assert_eq!(listed.as_array().expect("credentials").len(), 1);

    let invalid = call(
        &app,
        "GET",
        "/api/v1/api-credentials",
        ("authorization", &format!("Bearer {key_id}:wrong")),
        None,
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNAUTHORIZED);

    // A failed authentication is recorded in the API log.
    let logs = fixture
        .harness
        .state
        .operations
        .logs(&domain_operations::AuditLogFilter::default())
        .await
        .expect("logs");
    assert!(
        logs.iter().any(
            |entry| entry.kind() == domain_operations::AuditLogKind::Api && !entry.is_success()
        )
    );

    let restricted = json(
        call(
            &app,
            "POST",
            "/api/v1/api-credentials",
            ("cookie", &fixture.user),
            Some(serde_json::json!({
                "scope": "end_user",
                "allowed_ips": ["203.0.113.10"]
            })),
        )
        .await,
    )
    .await;
    let key_id = restricted["credential"]["key_id"].as_str().expect("key id");
    let secret = restricted["secret"].as_str().expect("secret");
    let refused = call(
        &app,
        "GET",
        "/api/v1/api-credentials",
        ("authorization", &format!("Bearer {key_id}:{secret}")),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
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
