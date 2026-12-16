//! Router tests for roles, subusers, and the server permission catalog.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Role, RoleId, RoleRepository};
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec};
use domain_users::UserRepository;
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId};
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

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");

    serde_json::from_slice(&bytes).expect("a JSON body")
}

fn server(owner: leaf_kernel::id::UserId, node: NodeId) -> Server {
    Server::new(
        ServerId::new(),
        owner,
        node,
        "mine".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    member: String,
    stranger: String,
    server: ServerId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);

    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    let owner = harness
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
    harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");

    let game = server(owner.id(), node);
    harness.servers.create(&game).await.expect("stored");

    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        member: login(&app, "member@example.com", "pw").await,
        stranger: login(&app, "stranger@example.com", "pw").await,
        server: game.id(),
        harness,
    }
}

async fn grant_role(harness: &Harness, email: &str, permissions: &[&str]) {
    let user = harness
        .users
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|user| user.email().as_str() == email)
        .expect("the account exists");
    let role = Role::new(
        RoleId::new(),
        format!("role-{}", RoleId::new()),
        permissions
            .iter()
            .map(|name| name.parse().expect("known permission"))
            .collect(),
        std::collections::BTreeSet::new(),
    )
    .expect("valid role");
    harness.roles.create(&role).await.expect("stored");
    harness
        .roles
        .assign_roles(user.id(), &[role.id()])
        .await
        .expect("assigned");
}

#[tokio::test]
async fn a_non_admin_without_role_permission_gets_403_on_roles() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles")
            .header("cookie", fixture.stranger.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_user_with_the_role_permission_passes() {
    let fixture = fixture().await;
    grant_role(
        &fixture.harness,
        "stranger@example.com",
        &["list role", "view role"],
    )
    .await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles")
            .header("cookie", fixture.stranger.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn root_admin_can_manage_roles() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", fixture.admin.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"node-viewer","permissions":["view node","list node"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let body = json(created).await;
    assert_eq!(body["name"], "node-viewer");
    assert_eq!(body["permissions"].as_array().expect("array").len(), 2);
}

#[tokio::test]
async fn a_role_assigned_to_users_cannot_be_deleted() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", fixture.admin.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"in-use","permissions":["view node"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let role_id = json(created).await["id"].as_str().expect("id").to_owned();

    let member = fixture
        .harness
        .users
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|user| user.email().as_str() == "member@example.com")
        .expect("exists");
    let parsed: RoleId = role_id.parse().expect("valid role id");
    fixture
        .harness
        .roles
        .assign_roles(member.id(), &[parsed])
        .await
        .expect("assigned");

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/roles/{role_id}"))
            .header("cookie", fixture.admin.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_root_admin_role_cannot_be_deleted() {
    let fixture = fixture().await;
    let root = fixture
        .harness
        .state
        .roles
        .ensure_root_admin()
        .await
        .expect("seeded");
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/roles/{}", root.id()))
            .header("cookie", fixture.admin.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_owner_adds_a_subuser_and_lists_it() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["file.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json(response).await;
    assert_eq!(created["email"], "member@example.com");
    let permissions = created["permissions"].as_array().expect("array");
    assert!(permissions.contains(&serde_json::json!("file.read")));
    assert!(permissions.contains(&serde_json::json!("websocket.connect")));

    let listed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    assert_eq!(page["data"].as_array().expect("array").len(), 1);
}

#[tokio::test]
async fn the_owner_cannot_add_themselves_as_a_subuser() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"owner@example.com","permissions":[]}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn adding_the_same_subuser_twice_is_409() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let body = r#"{"email":"member@example.com","permissions":["file.read"]}"#;

    let first = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_subuser_cannot_edit_their_own_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["user.update"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", fixture.member.clone())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"permissions":["file.read"]}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn removing_a_subuser_revokes_sftp_sessions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["file.sftp"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", fixture.owner.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let revoked = fixture.harness.revoker.revocations();
    assert_eq!(revoked.len(), 1);
    assert_eq!(revoked[0].0, fixture.server);
}

#[tokio::test]
async fn changing_permissions_records_the_new_set() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["file.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"permissions":["control.restart"]}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let permissions = body["permissions"].as_array().expect("array");
    assert!(permissions.contains(&serde_json::json!("control.restart")));

    let events = fixture.harness.access_events.events();
    let update = events
        .iter()
        .rev()
        .find(|event| event.event == "server:subuser.update")
        .expect("logged");
    assert!(update.permissions.contains(&"control.restart".to_owned()));
}

#[tokio::test]
async fn the_permission_catalog_lists_every_area_and_permission() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/permissions")
            .header("cookie", fixture.stranger.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let groups = body["groups"].as_array().expect("groups");
    let total: usize = groups
        .iter()
        .map(|group| group["permissions"].as_array().expect("array").len())
        .sum();
    assert_eq!(total, 44);
    let areas: Vec<&str> = groups
        .iter()
        .map(|group| group["area"].as_str().expect("area"))
        .collect();
    assert!(areas.contains(&"websocket"));
    assert!(areas.contains(&"settings"));
}

#[tokio::test]
async fn the_catalog_requires_a_session() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/permissions")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn assigning_the_root_admin_role_over_http_is_403() {
    let fixture = fixture().await;
    let root = fixture
        .harness
        .state
        .roles
        .ensure_root_admin()
        .await
        .expect("seeded");
    let member = fixture
        .harness
        .users
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|user| user.email().as_str() == "member@example.com")
        .expect("exists");
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/users/{}/roles", member.id()))
            .header("cookie", fixture.admin.clone())
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"roles":["{}"]}}"#, root.id())))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_non_root_admin_cannot_modify_a_root_admin() {
    let fixture = fixture().await;
    let root = fixture
        .harness
        .state
        .roles
        .ensure_root_admin()
        .await
        .expect("seeded");
    let member = fixture
        .harness
        .users
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|user| user.email().as_str() == "member@example.com")
        .expect("exists");
    fixture
        .harness
        .roles
        .assign_roles(member.id(), &[root.id()])
        .await
        .expect("assigned");
    grant_role(&fixture.harness, "stranger@example.com", &["update user"]).await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/users/{}/roles", member.id()))
            .header("cookie", fixture.stranger.clone())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"roles":[]}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
#[tokio::test]
async fn adding_an_unknown_email_creates_a_regular_account() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"invitee@example.com","permissions":["file.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
    let created = fixture
        .harness
        .users
        .find_by_email(&"invitee@example.com".parse().expect("valid email"))
        .await
        .expect("lookup")
        .expect("account created");
    assert!(!created.is_admin());
}

#[tokio::test]
async fn a_subuser_with_user_read_lists_subusers_while_one_without_is_refused() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["user.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);

    let allowed = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.member.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);

    let refused = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.stranger.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_subuser_without_user_read_gets_403_on_subuser_list() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let added = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.owner.clone())
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"member@example.com","permissions":["file.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.member.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_restricted_user_cannot_target_a_server_outside_their_nodes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let role = Role::new(
        RoleId::new(),
        "other-node",
        ["view server", "view user"]
            .into_iter()
            .map(|name| name.parse().expect("known permission"))
            .collect(),
        [NodeId::new()].into_iter().collect(),
    )
    .expect("valid role");
    fixture.harness.roles.create(&role).await.expect("stored");
    let stranger = fixture
        .harness
        .users
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|user| user.email().as_str() == "stranger@example.com")
        .expect("exists");
    fixture
        .harness
        .roles
        .assign_roles(stranger.id(), &[role.id()])
        .await
        .expect("assigned");

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", fixture.stranger.clone())
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn disabled_client_databases_map_to_403() {
    let features = app_access::ClientFeatures::new(false, false);
    let error = features.require_databases().expect_err("disabled");

    assert_eq!(error, leaf_kernel::error::DomainError::Forbidden);
    assert_eq!(
        http_core::ApiError::from(error).status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn creating_or_renaming_to_the_root_admin_name_is_422() {
    let fixture = fixture().await;
    let root = fixture
        .harness
        .state
        .roles
        .ensure_root_admin()
        .await
        .expect("seeded");
    let app = app(&fixture.harness);

    let create = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", fixture.admin.clone())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Root Admin","permissions":[]}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(create.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let rename = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/roles/{}", root.id()))
            .header("cookie", fixture.admin.clone())
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Renamed"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rename.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
