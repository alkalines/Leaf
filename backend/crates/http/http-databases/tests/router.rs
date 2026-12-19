//! Router tests for database hosts and server databases.

use std::str::FromStr;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{
    Permission, Role, RoleRepository, ServerPermissionSet, Subuser, SubuserId, SubuserRepository,
};
use domain_databases::{DatabaseHostId, ServerDatabaseRepository};
use domain_servers::{
    FeatureLimits, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_databases::router())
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

async fn call(
    app: &Router,
    method: &str,
    cookie: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

fn server(owner: UserId, node: NodeId, database_limit: u32) -> Server {
    let spec = ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("a valid server");
    server.set_feature_limits(FeatureLimits::new(database_limit, 0, 0));
    server
}

struct Fixture {
    harness: Harness,
    node: NodeId,
    admin: String,
    owner: String,
    owner_id: UserId,
    server_id: ServerId,
    server_short_id: String,
}

async fn fixture_with_limit(database_limit: u32) -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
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
    let record = server(owner.id(), node, database_limit);
    harness.servers.create(&record).await.expect("stored");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        server_id: record.id(),
        server_short_id: record.short_id().to_owned(),
        harness,
        node,
    }
}

async fn fixture() -> Fixture {
    fixture_with_limit(5).await
}

async fn create_host(
    app: &Router,
    cookie: &str,
    nodes: Vec<NodeId>,
    max: u32,
) -> serde_json::Value {
    let nodes: Vec<String> = nodes.iter().map(ToString::to_string).collect();
    let response = call(
        app,
        "POST",
        cookie,
        "/api/v1/database-hosts",
        Some(serde_json::json!({
            "name": "primary",
            "hostname": "db.internal",
            "port": 3306,
            "username": "root",
            "password": "secret",
            "max_databases": max,
            "nodes": nodes
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json(response).await
}

async fn grant_restricted(
    harness: &Harness,
    user_id: UserId,
    permissions: &[Permission],
    nodes: &[NodeId],
) {
    let role = Role::new(
        RoleId::new(),
        format!("restricted-{user_id}"),
        permissions.iter().copied().collect(),
        Some(nodes.iter().copied().collect()),
    )
    .expect("valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign(user_id, role.id())
        .await
        .expect("assigned");
}

async fn subuser_cookie(
    harness: &Harness,
    server_id: ServerId,
    email: &str,
    permissions: &[&str],
) -> String {
    let user = harness
        .state
        .auth
        .register(email, "pw")
        .await
        .expect("registers");
    let subuser = Subuser::new(
        SubuserId::new(),
        server_id,
        user.id(),
        ServerPermissionSet::from_names(permissions.iter().copied()),
    );
    harness.subusers.create(&subuser).await.expect("stored");
    let app = app(harness);
    login(&app, email, "pw").await
}

#[tokio::test]
async fn a_host_is_created_without_its_password_and_reports_not_full() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    assert_eq!(host["port"], 3306);
    assert_eq!(host["max_databases"], 10);
    assert_eq!(host["database_count"], 0);
    assert_eq!(host["full"], false);
    assert_eq!(host["has_credentials"], true);
    assert!(host.get("password").is_none());
    assert!(host.get("password_ciphertext").is_none());
    let id = host["id"].as_str().expect("an id");

    let listed =
        json(call(&app, "GET", &fixture.admin, "/api/v1/database-hosts", None).await).await;
    let entries = listed["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].get("password").is_none());

    let fetched = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/database-hosts/{id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(fetched["name"], "primary");
    assert!(fetched.get("password").is_none());

    let refused = call(&app, "GET", &fixture.owner, "/api/v1/database-hosts", None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let invalid = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/database-hosts",
        Some(serde_json::json!({
            "name": "broken",
            "hostname": "db.internal",
            "port": 0,
            "username": "root",
            "password": "secret",
            "max_databases": 10,
            "nodes": []
        })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_restricted_admin_sees_linked_and_global_hosts_and_cannot_choose_foreign_nodes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let other = NodeId::new();
    let linked = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let foreign = create_host(&app, &fixture.admin, vec![other], 10).await;
    let global = create_host(&app, &fixture.admin, Vec::new(), 10).await;

    let user = fixture
        .harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    grant_restricted(
        &fixture.harness,
        user.id(),
        &[
            Permission::DatabaseList,
            Permission::DatabaseView,
            Permission::DatabaseCreate,
            Permission::DatabaseUpdate,
        ],
        &[fixture.node],
    )
    .await;
    let restricted = login(&app, "restricted@example.com", "pw").await;

    let listed = json(call(&app, "GET", &restricted, "/api/v1/database-hosts", None).await).await;
    let ids: Vec<&str> = listed["data"]
        .as_array()
        .expect("a page")
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    assert!(ids.contains(&linked["id"].as_str().expect("an id")));
    assert!(ids.contains(&global["id"].as_str().expect("an id")));
    assert!(!ids.contains(&foreign["id"].as_str().expect("an id")));

    let hidden = call(
        &app,
        "PATCH",
        &restricted,
        &format!(
            "/api/v1/database-hosts/{}",
            foreign["id"].as_str().expect("an id")
        ),
        Some(serde_json::json!({"name": "renamed"})),
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);

    let forbidden = call(
        &app,
        "POST",
        &restricted,
        "/api/v1/database-hosts",
        Some(serde_json::json!({
            "name": "foreign",
            "hostname": "db2.internal",
            "port": 3306,
            "username": "root",
            "password": "secret",
            "max_databases": 10,
            "nodes": [other.to_string()]
        })),
    )
    .await;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    let updated = call(
        &app,
        "PATCH",
        &restricted,
        &format!(
            "/api/v1/database-hosts/{}",
            linked["id"].as_str().expect("an id")
        ),
        Some(serde_json::json!({"max_databases": 4})),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json(updated).await["max_databases"], 4);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers creation, listing, and password visibility"
)]
async fn creating_and_listing_a_database_respects_password_visibility() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%",
            "max_connections": 50
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let expected_name = format!("{}_app", fixture.server_short_id);
    assert_eq!(created["name"], expected_name);
    assert_eq!(created["username"], expected_name);
    assert_eq!(created["max_connections"], 50);
    let password = created["password"].as_str().expect("returned password");
    assert_ne!(password, "");
    let database_id = created["id"].as_str().expect("an id");
    assert!(fixture.harness.database_port.database_exists(
        DatabaseHostId::from_str(host_id).expect("uuid"),
        &expected_name
    ));

    let owner_list = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!(
                "/api/v1/servers/{}/databases?name=app&per_page=1&sort=name&direction=desc",
                fixture.server_id
            ),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(owner_list["data"][0]["password"], password);
    assert_eq!(owner_list["meta"]["per_page"], 1);
    assert_eq!(owner_list["meta"]["total"], 1);

    let reader = subuser_cookie(
        &fixture.harness,
        fixture.server_id,
        "reader@example.com",
        &["database.read"],
    )
    .await;
    let reader_list = json(
        call(
            &app,
            "GET",
            &reader,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            None,
        )
        .await,
    )
    .await;
    assert!(reader_list["data"][0].get("password").is_none());

    let viewer = subuser_cookie(
        &fixture.harness,
        fixture.server_id,
        "viewer@example.com",
        &["database.read", "database.view-password"],
    )
    .await;
    let viewer_list = json(
        call(
            &app,
            "GET",
            &viewer,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(viewer_list["data"][0]["password"], password);

    let stranger = subuser_cookie(
        &fixture.harness,
        fixture.server_id,
        "stranger@example.com",
        &["file.read"],
    )
    .await;
    let refused = call(
        &app,
        "GET",
        &stranger,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let rotate_refused = call(
        &app,
        "POST",
        &reader,
        &format!(
            "/api/v1/servers/{}/databases/{database_id}/rotate-password",
            fixture.server_id
        ),
        None,
    )
    .await;
    assert_eq!(rotate_refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn database_creation_is_rate_limited_per_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        domain_settings::RateLimitActionSetting::DatabaseCreate,
        domain_settings::RateLimitSetting::new(1, 60).expect("valid"),
    );
    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            rate_limits: Some(limits),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    fixture
        .harness
        .state
        .apply_panel_settings(&fixture.harness.state.settings.current_panel_settings())
        .expect("applied");

    let path = format!("/api/v1/servers/{}/databases", fixture.server_id);
    let body = |name: &str| serde_json::json!({ "host": host_id, "name": name, "remote": "%" });
    let refused = subuser_cookie(
        &fixture.harness,
        fixture.server_id,
        "no-db@example.com",
        &["file.read"],
    )
    .await;
    let denied = call(&app, "POST", &refused, &path, Some(body("denied"))).await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let throttled = call(&app, "POST", &refused, &path, Some(body("again"))).await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = json(throttled).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    let created = call(&app, "POST", &fixture.owner, &path, Some(body("app"))).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let limited = call(&app, "POST", &fixture.owner, &path, Some(body("other"))).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_database_connection_limit_is_applied_on_the_host() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");
    let host_uuid = DatabaseHostId::from_str(host_id).expect("uuid");

    let response = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%",
            "max_connections": 50
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json(response).await;
    assert_eq!(created["max_connections"], 50);
    let username = created["username"].as_str().expect("username");
    assert_eq!(
        fixture
            .harness
            .database_port
            .user_max_connections(host_uuid, username),
        Some(Some(50))
    );
    assert!(
        fixture
            .harness
            .database_port
            .calls()
            .iter()
            .any(|call| call == &format!("set_connection_limit:{username}"))
    );

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"][0]["max_connections"], 50);
}

#[tokio::test]
async fn invalid_names_limits_and_missing_hosts_map_to_the_documented_statuses() {
    let fixture = fixture_with_limit(1).await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");

    let invalid = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app;drop",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fixture.harness.database_port.calls(), Vec::<String>::new());

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let limit = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "second",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(limit.status(), StatusCode::CONFLICT);

    let no_host = fixture_with_limit(5).await;
    let mut no_random_state = no_host.harness.state.clone();
    no_random_state.features =
        http_core::ClientFeatures::default().with_databases_allow_random(false);
    let no_host_app = Router::new()
        .merge(http_sessions::router())
        .merge(http_databases::router())
        .layer(SessionManagerLayer::new(no_host.harness.store.clone()))
        .with_state(no_random_state);
    let missing = call(
        &no_host_app,
        "POST",
        &no_host.owner,
        &format!("/api/v1/servers/{}/databases", no_host.server_id),
        Some(serde_json::json!({
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_global_host_is_refused_without_random_selection() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let global = create_host(&app, &fixture.admin, Vec::new(), 10).await;
    let global_id_text = global["id"].as_str().expect("an id");
    let global_id = DatabaseHostId::from_str(global_id_text).expect("uuid");
    let mut state = fixture.harness.state.clone();
    state.features = http_core::ClientFeatures::default().with_databases_allow_random(false);
    let app = Router::new()
        .merge(http_sessions::router())
        .merge(http_databases::router())
        .layer(SessionManagerLayer::new(fixture.harness.store.clone()))
        .with_state(state);

    let omitted = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(omitted.status(), StatusCode::CONFLICT);

    let explicit = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": global_id_text,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(explicit.status(), StatusCode::CONFLICT);

    assert_eq!(fixture.harness.database_port.calls(), Vec::<String>::new());
    assert_eq!(fixture.harness.database_port.database_count(global_id), 0);
}

#[tokio::test]
async fn a_full_host_refuses_new_databases() {
    let fixture = fixture_with_limit(5).await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 1).await;
    let host_id = host["id"].as_str().expect("an id");

    let first = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "second",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);

    let listed =
        json(call(&app, "GET", &fixture.admin, "/api/v1/database-hosts", None).await).await;
    assert_eq!(listed["data"][0]["full"], true);
    assert_eq!(listed["data"][0]["database_count"], 1);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers rotation, failed rotation, deletion, and listing"
)]
async fn rotation_deletion_and_failure_visibility_work_end_to_end() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");
    let host_uuid = DatabaseHostId::from_str(host_id).expect("uuid");

    let created = json(
        call(
            &app,
            "POST",
            &fixture.owner,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            Some(serde_json::json!({
                "host": host_id,
                "name": "app",
                "remote": "%"
            })),
        )
        .await,
    )
    .await;
    let database_id = created["id"].as_str().expect("an id");
    let old_password = created["password"].as_str().expect("password").to_owned();
    let username = created["username"].as_str().expect("username").to_owned();

    let rotated = call(
        &app,
        "POST",
        &fixture.owner,
        &format!(
            "/api/v1/servers/{}/databases/{database_id}/rotate-password",
            fixture.server_id
        ),
        None,
    )
    .await;
    assert_eq!(rotated.status(), StatusCode::OK);
    let rotated = json(rotated).await;
    let new_password = rotated["password"].as_str().expect("password").to_owned();
    assert_ne!(new_password, old_password);
    assert_eq!(
        fixture
            .harness
            .database_port
            .user_password(host_uuid, &username),
        Some(new_password.clone())
    );

    fixture
        .harness
        .database_port
        .fail_rotations(Some("host refused".to_owned()));
    let failed = call(
        &app,
        "POST",
        &fixture.owner,
        &format!(
            "/api/v1/servers/{}/databases/{database_id}/rotate-password",
            fixture.server_id
        ),
        None,
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        fixture
            .harness
            .database_port
            .user_password(host_uuid, &username),
        Some(new_password.clone())
    );

    let deleted = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!(
            "/api/v1/servers/{}/databases/{database_id}",
            fixture.server_id
        ),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(
        !fixture
            .harness
            .database_port
            .database_exists(host_uuid, &username)
    );
    assert!(
        !fixture
            .harness
            .database_port
            .user_exists(host_uuid, &username)
    );

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"].as_array().expect("a list").len(), 0);
}

#[tokio::test]
async fn client_database_creation_is_refused_when_the_feature_is_disabled() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;

    let mut state = fixture.harness.state.clone();
    state.features = http_core::ClientFeatures::new(true, false);
    let disabled = Router::new()
        .merge(http_sessions::router())
        .merge(http_databases::router())
        .layer(SessionManagerLayer::new(fixture.harness.store.clone()))
        .with_state(state);

    let refused = call(
        &disabled,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host["id"].as_str().expect("an id"),
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn deleting_a_host_with_databases_is_a_conflict_and_an_empty_host_deletes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");
    call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;

    let conflict = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/database-hosts/{host_id}"),
        None,
    )
    .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);

    let empty = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!(
            "/api/v1/database-hosts/{}",
            empty["id"].as_str().expect("an id")
        ),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let missing = call(
        &app,
        "GET",
        &fixture.admin,
        &format!(
            "/api/v1/database-hosts/{}",
            empty["id"].as_str().expect("an id")
        ),
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn random_host_and_generated_name_are_used_when_both_are_omitted() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, Vec::new(), 10).await;
    let host_id = host["id"].as_str().expect("an id");
    let host_uuid = DatabaseHostId::from_str(host_id).expect("uuid");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({ "remote": "%" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let body = json(created).await;
    assert_eq!(body["host_id"], host_id);
    let name = body["name"].as_str().expect("a name");
    let generated = name
        .strip_prefix(&format!("{}_", fixture.server_short_id))
        .expect("the generated name carries the server prefix");
    assert_ne!(generated, "");
    assert!(
        generated
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    );
    assert_eq!(body["username"], name);
    assert!(body["password"].as_str().is_some());
    assert!(
        fixture
            .harness
            .database_port
            .database_exists(host_uuid, name)
    );
}

#[tokio::test]
async fn client_database_creation_follows_the_runtime_panel_setting() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            client_databases_enabled: Some(false),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(fixture.harness.database_port.calls(), Vec::<String>::new());
    assert_eq!(
        fixture
            .harness
            .server_databases
            .list_by_server(fixture.server_id)
            .await
            .expect("lists"),
        Vec::<domain_databases::ServerDatabase>::new()
    );

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            client_databases_enabled: Some(true),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn random_database_host_selection_follows_the_runtime_panel_setting() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let linked = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let global = create_host(&app, &fixture.admin, Vec::new(), 10).await;
    let linked_id = linked["id"].as_str().expect("an id");
    let global_id = global["id"].as_str().expect("an id");

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            client_databases_allow_random: Some(false),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let omitted_name = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": linked_id,
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(omitted_name.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let explicit_global = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": global_id,
            "name": "app",
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(explicit_global.status(), StatusCode::CONFLICT);
    assert_eq!(fixture.harness.database_port.calls(), Vec::<String>::new());

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            client_databases_allow_random: Some(true),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({ "remote": "%" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn omitting_the_name_without_random_selection_is_unprocessable() {
    let fixture = fixture().await;
    let mut state = fixture.harness.state.clone();
    state.features = http_core::ClientFeatures::default().with_databases_allow_random(false);
    let app = Router::new()
        .merge(http_sessions::router())
        .merge(http_databases::router())
        .layer(SessionManagerLayer::new(fixture.harness.store.clone()))
        .with_state(state);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/databases", fixture.server_id),
        Some(serde_json::json!({
            "host": host["id"].as_str().expect("an id"),
            "remote": "%"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fixture.harness.database_port.calls(), Vec::<String>::new());
}

#[tokio::test]
async fn creating_a_database_with_an_api_key_records_the_access_token() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let host_id = host["id"].as_str().expect("an id");
    let (key_id, secret) = fixture.harness.issue_api_key(fixture.owner_id, &[]).await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/databases", fixture.server_id))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "host": host_id,
                    "name": "app",
                    "remote": "%"
                })
                .to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let recorded = fixture
        .harness
        .activity_access_token("server:database.create")
        .await;
    assert_eq!(recorded, Some(key_id));
}

#[tokio::test]
async fn a_server_database_backup_reports_its_location_and_records_activity() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, vec![fixture.node], 10).await;
    let created = json(
        call(
            &app,
            "POST",
            &fixture.owner,
            &format!("/api/v1/servers/{}/databases", fixture.server_id),
            Some(serde_json::json!({
                "host": host["id"].as_str().expect("an id"),
                "name": "app",
                "remote": "%"
            })),
        )
        .await,
    )
    .await;
    let database_id = created["id"].as_str().expect("an id");
    let database_name = created["name"].as_str().expect("a name");

    let response = call(
        &app,
        "POST",
        &fixture.owner,
        &format!(
            "/api/v1/servers/{}/databases/{database_id}/backup",
            fixture.server_id
        ),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let backup = json(response).await;
    assert_eq!(backup["database_id"], database_id);
    let location = backup["location"].as_str().expect("location");
    assert_ne!(location, "");
    assert!(backup["size_bytes"].as_u64().expect("size") > 0);
    assert!(
        fixture
            .harness
            .database_port
            .calls()
            .contains(&format!("dump_database:{database_name}"))
    );
    assert_eq!(
        fixture.harness.archives.archive(location),
        Some(format!("-- dump of {database_name}\n").into_bytes())
    );

    assert_eq!(
        fixture
            .harness
            .activity_access_token("server:database.backup")
            .await,
        None
    );
}

#[tokio::test]
async fn the_database_host_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    for (name, hostname) in [("zeta", "db-b.internal"), ("alpha", "db-a.internal")] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/database-hosts",
            Some(serde_json::json!({
                "name": name,
                "hostname": hostname,
                "port": 3306,
                "username": "root",
                "password": "secret",
                "max_databases": 10,
                "nodes": []
            })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{name}");
    }
    let names = |page: &serde_json::Value| -> Vec<String> {
        page["data"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|host| host["name"].as_str().expect("a name").to_owned())
            .collect()
    };

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/database-hosts?name=ALP",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&filtered), ["alpha"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_hostname = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/database-hosts?hostname=db-a",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&by_hostname), ["alpha"]);

    let sorted = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/database-hosts?sort=hostname",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&sorted), ["alpha", "zeta"]);

    let descending = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/database-hosts?sort=hostname&direction=desc&per_page=1&page=1",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&descending), ["zeta"]);
    assert_eq!(descending["meta"]["per_page"], 1);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/database-hosts?sort=port",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
