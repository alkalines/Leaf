//! Router tests: the permission catalog, role CRUD, assignments and the
//! permission checks behind every endpoint.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Permission, Role, RoleRepository as _};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec};
use domain_users::UserRepository as _;
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};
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
    assert_eq!(role["assigned_users"], 0);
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
    let document = json(listed).await;
    let listed_role = document["data"]
        .as_array()
        .expect("roles")
        .iter()
        .find(|entry| entry["id"].as_str() == Some(role_id.as_str()))
        .expect("the created role");
    assert_eq!(listed_role["assigned_users"], 1);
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

fn server(owner: UserId, node: NodeId) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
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

struct SubuserFixture {
    harness: Harness,
    app: Router,
    owner: String,
    owner_id: UserId,
    member: String,
    stranger: String,
    admin: String,
    stranger_id: UserId,
    server: ServerId,
}

async fn subuser_fixture() -> SubuserFixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let owner_id = account(&harness, "owner@example.com", "pw").await;
    let _member_id = account(&harness, "member@example.com", "pw").await;
    let stranger_id = account(&harness, "stranger@example.com", "pw").await;
    let _admin_id = account(&harness, "admin@example.com", "pw").await;
    let game = server(owner_id, node);
    harness.servers.create(&game).await.expect("stored");
    let app = app(&harness);
    let owner = login(&app, "owner@example.com", "pw").await;
    let member = login(&app, "member@example.com", "pw").await;
    let stranger = login(&app, "stranger@example.com", "pw").await;
    let admin = login(&app, "admin@example.com", "pw").await;

    SubuserFixture {
        harness,
        app,
        owner,
        owner_id,
        member,
        stranger,
        admin,
        stranger_id,
        server: game.id(),
    }
}

async fn grant_permission(harness: &Harness, email: &str, permission: Permission) {
    let user = harness
        .users
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|user| user.email().as_str() == email)
        .expect("the account exists");
    harness.grant(user.id(), permission).await;
}

async fn add_subuser(app: &Router, cookie: &str, server: ServerId, body: &str) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{server}/subusers"))
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .expect("a valid request"),
    )
    .await
}

#[tokio::test]
async fn the_owner_adds_a_subuser_and_lists_it() {
    let fixture = subuser_fixture().await;

    let response = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read"]}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json(response).await;
    assert_eq!(created["email"], "member@example.com");
    let permissions = created["permissions"].as_array().expect("array");
    assert!(permissions.contains(&serde_json::json!("file.read")));
    assert!(permissions.contains(&serde_json::json!("websocket.connect")));

    let listed = send(
        &fixture.app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", &fixture.owner)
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
    let fixture = subuser_fixture().await;

    let response = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"owner@example.com","permissions":[]}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn adding_the_same_subuser_twice_is_409() {
    let fixture = subuser_fixture().await;
    let body = r#"{"email":"member@example.com","permissions":["file.read"]}"#;

    let first = add_subuser(&fixture.app, &fixture.owner, fixture.server, body).await;
    assert_eq!(first.status(), StatusCode::CREATED);

    let second = add_subuser(&fixture.app, &fixture.owner, fixture.server, body).await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_subuser_cannot_edit_their_own_permissions() {
    let fixture = subuser_fixture().await;

    let added = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["user.update"]}"#,
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &fixture.app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", &fixture.member)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"permissions":["file.read"]}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn removing_a_subuser_revokes_sftp_sessions() {
    let fixture = subuser_fixture().await;

    let added = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.sftp"]}"#,
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &fixture.app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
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
    let fixture = subuser_fixture().await;

    let added = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read"]}"#,
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let user_id = json(added).await["user_id"]
        .as_str()
        .expect("id")
        .to_owned();

    let response = send(
        &fixture.app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/subusers/{user_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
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
async fn the_server_permission_catalog_lists_every_area_and_permission() {
    let fixture = subuser_fixture().await;

    let response = send(
        &fixture.app,
        Request::builder()
            .uri("/api/v1/server-permissions")
            .header("cookie", &fixture.stranger)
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
async fn the_server_permission_catalog_requires_a_session() {
    let fixture = subuser_fixture().await;

    let response = send(
        &fixture.app,
        Request::builder()
            .uri("/api/v1/server-permissions")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn adding_an_unknown_email_creates_a_regular_account() {
    let fixture = subuser_fixture().await;

    let response = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"invitee@example.com","permissions":["file.read"]}"#,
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
    let fixture = subuser_fixture().await;

    let added = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["user.read"]}"#,
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);

    let allowed = send(
        &fixture.app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", &fixture.member)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);

    let refused = send(
        &fixture.app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_subuser_without_user_read_gets_403_on_subuser_list() {
    let fixture = subuser_fixture().await;

    let added = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read"]}"#,
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);

    let response = send(
        &fixture.app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", &fixture.member)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_restricted_admin_cannot_target_a_server_outside_their_nodes() {
    let fixture = subuser_fixture().await;
    let role = Role::new(
        RoleId::new(),
        "other-node",
        [Permission::SubuserList].into_iter().collect(),
        Some([NodeId::new()].into_iter().collect()),
    )
    .expect("valid role");
    fixture.harness.roles.create(&role).await.expect("stored");
    fixture
        .harness
        .roles
        .assign(fixture.stranger_id, role.id())
        .await
        .expect("assigned");

    let response = send(
        &fixture.app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_admin_with_subuser_create_adds_a_subuser_to_any_server() {
    let fixture = subuser_fixture().await;
    grant_permission(
        &fixture.harness,
        "admin@example.com",
        Permission::SubuserCreate,
    )
    .await;

    let response = add_subuser(
        &fixture.app,
        &fixture.admin,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read"]}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn an_admin_without_subuser_permission_is_refused() {
    let fixture = subuser_fixture().await;
    grant_permission(
        &fixture.harness,
        "admin@example.com",
        Permission::ServerView,
    )
    .await;

    let response = add_subuser(
        &fixture.app,
        &fixture.admin,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read"]}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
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
async fn subuser_creation_is_rate_limited_per_server() {
    let fixture = subuser_fixture().await;

    for index in 0..10 {
        let body = format!(r#"{{"email":"member{index}@example.com","permissions":[]}}"#);
        let response = add_subuser(&fixture.app, &fixture.owner, fixture.server, &body).await;
        assert_eq!(response.status(), StatusCode::CREATED, "subuser {index}");
    }

    let overflow = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"overflow@example.com","permissions":[]}"#,
    )
    .await;

    assert_eq!(overflow.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn refused_subuser_attempts_are_throttled_on_their_own_key() {
    let fixture = subuser_fixture().await;

    for _ in 0..10 {
        let response = add_subuser(
            &fixture.app,
            &fixture.stranger,
            fixture.server,
            r#"{"email":"nobody@example.com","permissions":[]}"#,
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    let throttled = add_subuser(
        &fixture.app,
        &fixture.stranger,
        fixture.server,
        r#"{"email":"nobody@example.com","permissions":[]}"#,
    )
    .await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);

    // The refused caller did not consume the owner's allowance.
    let allowed = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":[]}"#,
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn extension_permissions_appear_in_role_and_subuser_catalogs() {
    let harness = Harness::new(NodeId::new());
    harness
        .state
        .extensions
        .register(
            "audit",
            domain_extensions::ResolvedExtensionPoints {
                permissions: vec![
                    domain_extensions::ExtensionPermission {
                        name: "audit view".into(),
                        description: "Read the audit screen".into(),
                        scope: domain_extensions::PermissionScope::Role,
                    },
                    domain_extensions::ExtensionPermission {
                        name: "audit.read".into(),
                        description: "Read server audit entries".into(),
                        scope: domain_extensions::PermissionScope::Subuser,
                    },
                ],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");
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
    let role_permissions: Vec<&str> = document["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .flat_map(|group| group["permissions"].as_array().expect("permissions"))
        .filter_map(|permission| permission.as_str())
        .collect();
    assert!(role_permissions.contains(&"audit view"));

    let server_catalog = send(
        &app,
        Request::builder()
            .uri("/api/v1/server-permissions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(server_catalog.status(), StatusCode::OK);
    let body = json(server_catalog).await;
    let audit = body["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .find(|group| group["area"] == "audit")
        .expect("extension area");
    assert!(
        audit["permissions"]
            .as_array()
            .expect("permissions")
            .iter()
            .any(|permission| permission == "audit.read")
    );
}

#[tokio::test]
async fn extension_role_permissions_can_be_granted_and_reported() {
    let harness = Harness::new(NodeId::new());
    harness
        .state
        .extensions
        .register(
            "audit",
            domain_extensions::ResolvedExtensionPoints {
                permissions: vec![
                    domain_extensions::ExtensionPermission {
                        name: "audit view".into(),
                        description: "Read the audit screen".into(),
                        scope: domain_extensions::PermissionScope::Role,
                    },
                    domain_extensions::ExtensionPermission {
                        name: "audit.read".into(),
                        description: "Read server audit entries".into(),
                        scope: domain_extensions::PermissionScope::Subuser,
                    },
                ],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");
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
                r#"{"name":"auditors","permissions":["node list","audit view"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let role = json(created).await;
    let permissions = role["permissions"].as_array().expect("permissions");
    assert!(permissions.contains(&serde_json::json!("node list")));
    assert!(permissions.contains(&serde_json::json!("audit view")));
    let role_id = role["id"].as_str().expect("id").to_owned();

    let unknown = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/roles")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"broken","permissions":["audit delete"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);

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

    let target_cookie = login(&app, "target@example.com", "pw").await;
    let effective = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/permissions")
            .header("cookie", &target_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(effective.status(), StatusCode::OK);
    let names = json(effective).await;
    assert!(
        names["data"]
            .as_array()
            .expect("permissions")
            .contains(&serde_json::json!("audit view")),
        "the extension permission is part of the effective permissions"
    );
}

#[tokio::test]
async fn extension_subuser_permissions_can_be_granted() {
    let fixture = subuser_fixture().await;
    fixture
        .harness
        .state
        .extensions
        .register(
            "audit",
            domain_extensions::ResolvedExtensionPoints {
                permissions: vec![domain_extensions::ExtensionPermission {
                    name: "audit.read".into(),
                    description: "Read server audit entries".into(),
                    scope: domain_extensions::PermissionScope::Subuser,
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");

    let response = add_subuser(
        &fixture.app,
        &fixture.owner,
        fixture.server,
        r#"{"email":"member@example.com","permissions":["file.read","audit.read","audit.nope"]}"#,
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json(response).await;
    let permissions = created["permissions"].as_array().expect("array");
    assert!(permissions.contains(&serde_json::json!("file.read")));
    assert!(permissions.contains(&serde_json::json!("audit.read")));
    assert!(
        !permissions.contains(&serde_json::json!("audit.nope")),
        "unregistered extension permissions are discarded"
    );
}

#[tokio::test]
async fn adding_a_subuser_with_an_api_key_records_the_access_token() {
    let fixture = subuser_fixture().await;
    let (key_id, secret) = fixture.harness.issue_api_key(fixture.owner_id, &[]).await;

    let response = send(
        &fixture.app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/subusers", fixture.server))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"new@example.com","permissions":["file.read"]}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let recorded = fixture
        .harness
        .activity_access_token("server:subuser.create")
        .await;
    assert_eq!(recorded, Some(key_id));
}

async fn role_names(app: &Router, cookie: &str, query: &str) -> Vec<String> {
    let response = send(
        app,
        Request::builder()
            .uri(format!("/api/v1/roles{query}"))
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "{query}");
    let page = json(response).await;
    page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|role| role["name"].as_str().expect("a name").to_owned())
        .collect()
}

#[tokio::test]
async fn the_role_list_filters_sorts_and_paginates() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin).await;
    let cookie = login(&app, "admin@example.com", "pw").await;
    for name in ["zeta", "alpha"] {
        let created = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/v1/roles")
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"name":"{name}","permissions":["node list"]}}"#
                )))
                .expect("a valid request"),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{name}");
    }

    assert_eq!(role_names(&app, &cookie, "?name=ALP").await, ["alpha"]);
    assert_eq!(
        role_names(&app, &cookie, "?sort=name").await,
        ["Root Admin", "alpha", "zeta"]
    );
    assert_eq!(
        role_names(&app, &cookie, "?sort=name&direction=desc").await,
        ["zeta", "alpha", "Root Admin"]
    );

    let paged = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles?sort=name&per_page=1&page=2")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(paged.status(), StatusCode::OK);
    let paged = json(paged).await;
    assert_eq!(paged["data"][0]["name"], "alpha");
    assert_eq!(paged["meta"]["total"], 3);
    assert_eq!(paged["meta"]["page"], 2);

    let unknown = send(
        &app,
        Request::builder()
            .uri("/api/v1/roles?sort=permissions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

async fn subuser_emails(app: &Router, cookie: &str, server: ServerId, query: &str) -> Vec<String> {
    let response = send(
        app,
        Request::builder()
            .uri(format!("/api/v1/servers/{server}/subusers{query}"))
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "{query}");
    let page = json(response).await;
    page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|subuser| subuser["email"].as_str().expect("an email").to_owned())
        .collect()
}

#[tokio::test]
async fn the_subuser_list_filters_sorts_and_paginates() {
    let fixture = subuser_fixture().await;
    for email in ["member@example.com", "stranger@example.com"] {
        let added = add_subuser(
            &fixture.app,
            &fixture.owner,
            fixture.server,
            &format!(r#"{{"email":"{email}","permissions":["file.read"]}}"#),
        )
        .await;
        assert_eq!(added.status(), StatusCode::CREATED, "{email}");
    }

    assert_eq!(
        subuser_emails(
            &fixture.app,
            &fixture.owner,
            fixture.server,
            "?email=stranger"
        )
        .await,
        ["stranger@example.com"]
    );
    assert_eq!(
        subuser_emails(&fixture.app, &fixture.owner, fixture.server, "?sort=email").await,
        ["member@example.com", "stranger@example.com"]
    );
    assert_eq!(
        subuser_emails(
            &fixture.app,
            &fixture.owner,
            fixture.server,
            "?sort=email&direction=desc"
        )
        .await,
        ["stranger@example.com", "member@example.com"]
    );

    let paged = send(
        &fixture.app,
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/subusers?sort=email&per_page=1&page=2",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(paged.status(), StatusCode::OK);
    let paged = json(paged).await;
    assert_eq!(paged["data"][0]["email"], "stranger@example.com");
    assert_eq!(paged["meta"]["total"], 2);
    assert_eq!(paged["meta"]["page"], 2);

    let unknown = send(
        &fixture.app,
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/subusers?sort=permissions",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
