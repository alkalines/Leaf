//! Router tests for mounts: CRUD, validation, associations, node scoping, and
//! user mount attach/detach.

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{
    Permission, Role, RoleRepository as _, ServerPermissionSet, Subuser, SubuserId,
    SubuserRepository as _,
};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{EggId, NodeId, RoleId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_mounts::router())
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

async fn account(harness: &Harness, email: &str, password: &str) -> UserId {
    let created = harness
        .state
        .auth
        .register(email, password)
        .await
        .expect("registers");
    created.id()
}

fn mount_body(name: &str, source: &str, target: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "description": "shared volume",
        "source": source,
        "target": target,
        "read_only": false,
        "user_mountable": true,
    })
}

async fn create_mount(
    app: &Router,
    cookie: &str,
    name: &str,
    source: &str,
    target: &str,
) -> serde_json::Value {
    let response = call(
        app,
        "POST",
        cookie,
        "/api/v1/mounts",
        Some(mount_body(name, source, target)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json(response).await
}

async fn associate_node(app: &Router, cookie: &str, mount_id: &str, node: NodeId) -> Response {
    call(
        app,
        "POST",
        cookie,
        &format!("/api/v1/mounts/{mount_id}/nodes"),
        Some(serde_json::json!({ "node_id": node.to_string() })),
    )
    .await
}

struct Fixture {
    harness: Harness,
    app: Router,
    admin: String,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin_id = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin_id).await;
    let admin = login(&app, "admin@example.com", "pw").await;
    Fixture {
        harness,
        app,
        admin,
    }
}

#[tokio::test]
async fn an_administrator_creates_lists_updates_and_deletes_a_mount() {
    let fixture = fixture().await;
    let created = create_mount(
        &fixture.app,
        &fixture.admin,
        "shared",
        "/srv/shared",
        "/mnt/shared",
    )
    .await;
    assert_eq!(created["name"], "shared");
    assert_eq!(created["source"], "/srv/shared");
    assert_eq!(created["target"], "/mnt/shared");
    let id = created["id"].as_str().expect("an id");

    let listed = call(&fixture.app, "GET", &fixture.admin, "/api/v1/mounts", None).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["source"], "/srv/shared");

    let fetched = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        None,
    )
    .await;
    assert_eq!(fetched.status(), StatusCode::OK);

    let updated = call(
        &fixture.app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        Some(mount_body("shared", "/srv/shared", "/mnt/updated")),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json(updated).await["target"], "/mnt/updated");

    let removed = call(
        &fixture.app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        None,
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);

    let gone = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        None,
    )
    .await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_reserved_source_path_or_the_container_home_target_is_422() {
    let fixture = fixture().await;
    let reserved = call(
        &fixture.app,
        "POST",
        &fixture.admin,
        "/api/v1/mounts",
        Some(mount_body("bad", "/etc/passwd", "/mnt/shared")),
    )
    .await;
    assert_eq!(reserved.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let container = call(
        &fixture.app,
        "POST",
        &fixture.admin,
        "/api/v1/mounts",
        Some(mount_body("bad", "/srv/shared", "/home/container")),
    )
    .await;
    assert_eq!(container.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_duplicate_mount_name_is_409() {
    let fixture = fixture().await;
    create_mount(
        &fixture.app,
        &fixture.admin,
        "shared",
        "/srv/shared",
        "/mnt/shared",
    )
    .await;

    let duplicate = call(
        &fixture.app,
        "POST",
        &fixture.admin,
        "/api/v1/mounts",
        Some(mount_body("shared", "/srv/other", "/mnt/other")),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn node_and_egg_associations_are_read_back_and_removed() {
    let fixture = fixture().await;
    let created = create_mount(
        &fixture.app,
        &fixture.admin,
        "shared",
        "/srv/shared",
        "/mnt/shared",
    )
    .await;
    let id = created["id"].as_str().expect("an id");
    let node = NodeId::new();
    let egg = EggId::new();

    let node_added = call(
        &fixture.app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/nodes"),
        Some(serde_json::json!({ "node_id": node.to_string() })),
    )
    .await;
    assert_eq!(node_added.status(), StatusCode::NO_CONTENT);

    let egg_added = call(
        &fixture.app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/eggs"),
        Some(serde_json::json!({ "egg_id": egg.to_string() })),
    )
    .await;
    assert_eq!(egg_added.status(), StatusCode::NO_CONTENT);

    let nodes = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/nodes?id={node}&per_page=1&sort=id"),
        None,
    )
    .await;
    assert_eq!(nodes.status(), StatusCode::OK);
    let nodes = json(nodes).await;
    assert_eq!(nodes["data"], serde_json::json!([node.to_string()]));
    assert_eq!(nodes["meta"]["page"], 1);
    assert_eq!(nodes["meta"]["per_page"], 1);
    assert_eq!(nodes["meta"]["total"], 1);

    let eggs = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/eggs?id={egg}&per_page=1&sort=id"),
        None,
    )
    .await;
    assert_eq!(eggs.status(), StatusCode::OK);
    let eggs = json(eggs).await;
    assert_eq!(eggs["data"], serde_json::json!([egg.to_string()]));
    assert_eq!(eggs["meta"]["total"], 1);

    let fetched = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        None,
    )
    .await;
    let body = json(fetched).await;
    assert_eq!(body["nodes"], serde_json::json!([node.to_string()]));
    assert_eq!(body["eggs"], serde_json::json!([egg.to_string()]));

    let node_removed = call(
        &fixture.app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/nodes/{node}"),
        None,
    )
    .await;
    assert_eq!(node_removed.status(), StatusCode::NO_CONTENT);

    let nodes = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}/nodes"),
        None,
    )
    .await;
    let nodes = json(nodes).await;
    assert_eq!(nodes["data"], serde_json::json!([]));
    assert_eq!(nodes["meta"]["total"], 0);

    let still_there = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/mounts/{id}"),
        None,
    )
    .await;
    assert_eq!(still_there.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_node_restricted_administrator_lists_and_chooses_only_their_nodes() {
    let fixture = fixture().await;
    let mine = NodeId::new();
    let other = NodeId::new();

    let on_mine = create_mount(
        &fixture.app,
        &fixture.admin,
        "mine",
        "/srv/mine",
        "/mnt/mine",
    )
    .await;
    let mine_id = on_mine["id"].as_str().expect("an id");
    let added = associate_node(&fixture.app, &fixture.admin, mine_id, mine).await;
    assert_eq!(added.status(), StatusCode::NO_CONTENT);

    let on_other = create_mount(
        &fixture.app,
        &fixture.admin,
        "other",
        "/srv/other",
        "/mnt/other",
    )
    .await;
    let other_id = on_other["id"].as_str().expect("an id");
    let added = associate_node(&fixture.app, &fixture.admin, other_id, other).await;
    assert_eq!(added.status(), StatusCode::NO_CONTENT);

    let everywhere =
        create_mount(&fixture.app, &fixture.admin, "all", "/srv/all", "/mnt/all").await;
    let all_id = everywhere["id"].as_str().expect("an id");

    let restricted = account(&fixture.harness, "restricted@example.com", "pw").await;
    let role = Role::new(
        RoleId::new(),
        "mount-operators".to_owned(),
        BTreeSet::from([
            Permission::MountList,
            Permission::MountView,
            Permission::MountCreate,
            Permission::MountUpdate,
            Permission::MountDelete,
        ]),
        Some(BTreeSet::from([mine])),
    )
    .expect("a valid role");
    fixture.harness.roles.create(&role).await.expect("stored");
    fixture
        .harness
        .roles
        .assign(restricted, role.id())
        .await
        .expect("assigned");
    let cookie = login(&fixture.app, "restricted@example.com", "pw").await;

    let listed = call(&fixture.app, "GET", &cookie, "/api/v1/mounts", None).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    let names: Vec<&str> = page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|mount| mount["name"].as_str().expect("a name"))
        .collect();
    assert!(names.contains(&"mine"), "{names:?}");
    assert!(names.contains(&"all"), "{names:?}");
    assert!(!names.contains(&"other"), "{names:?}");

    let hidden = call(
        &fixture.app,
        "GET",
        &cookie,
        &format!("/api/v1/mounts/{other_id}"),
        None,
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);

    let refused = associate_node(&fixture.app, &cookie, all_id, other).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let allowed = associate_node(&fixture.app, &cookie, all_id, mine).await;
    assert_eq!(allowed.status(), StatusCode::NO_CONTENT);
}

fn server(owner: UserId, node: NodeId) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "game".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

#[tokio::test]
async fn a_user_with_mount_update_attaches_and_detaches_a_user_mountable_mount() {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin_id = account(&harness, "admin@example.com", "pw").await;
    harness.grant_root_admin(admin_id).await;
    let owner_id = account(&harness, "owner@example.com", "pw").await;
    let member_id = account(&harness, "member@example.com", "pw").await;
    let game = server(owner_id, node);
    harness.servers.create(&game).await.expect("stored");
    let subuser = Subuser::new(
        SubuserId::new(),
        game.id(),
        member_id,
        ServerPermissionSet::from_names(["mount.read", "mount.update"]),
    );
    harness.subusers.create(&subuser).await.expect("subuser");
    let admin = login(&app, "admin@example.com", "pw").await;
    let member = login(&app, "member@example.com", "pw").await;

    let mountable = create_mount(&app, &admin, "shared", "/srv/shared", "/mnt/shared").await;
    let mount_id = mountable["id"].as_str().expect("an id");

    let attached = call(
        &app,
        "POST",
        &member,
        &format!("/api/v1/servers/{}/mounts", game.id()),
        Some(serde_json::json!({ "mount_id": mount_id })),
    )
    .await;
    assert_eq!(attached.status(), StatusCode::NO_CONTENT);

    let listed = call(
        &app,
        "GET",
        &member,
        &format!(
            "/api/v1/servers/{}/mounts?name=shared&per_page=1&sort=name&direction=desc",
            game.id()
        ),
        None,
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let mounts = json(listed).await;
    assert_eq!(mounts["data"].as_array().expect("a list").len(), 1);
    assert_eq!(mounts["data"][0]["id"], mount_id);
    assert_eq!(mounts["meta"]["total"], 1);

    let detached = call(
        &app,
        "DELETE",
        &member,
        &format!("/api/v1/servers/{}/mounts/{mount_id}", game.id()),
        None,
    )
    .await;
    assert_eq!(detached.status(), StatusCode::NO_CONTENT);

    let listed = call(
        &app,
        "GET",
        &member,
        &format!("/api/v1/servers/{}/mounts", game.id()),
        None,
    )
    .await;
    let empty = json(listed).await;
    assert_eq!(empty["data"], serde_json::json!([]));
    assert_eq!(empty["meta"]["total"], 0);

    let mut private = mount_body("private", "/srv/private", "/mnt/private");
    private["user_mountable"] = serde_json::json!(false);
    let created = call(&app, "POST", &admin, "/api/v1/mounts", Some(private)).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let private_id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let refused = call(
        &app,
        "POST",
        &member,
        &format!("/api/v1/servers/{}/mounts", game.id()),
        Some(serde_json::json!({ "mount_id": private_id })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn updating_a_mount_audits_changed_fields_and_skips_unchanged_saves() {
    let fixture = fixture().await;
    let created = create_mount(
        &fixture.app,
        &fixture.admin,
        "shared",
        "/srv/shared",
        "/mnt/shared",
    )
    .await;
    let id = created["id"].as_str().expect("an id").to_owned();

    for _ in 0..2 {
        let updated = call(
            &fixture.app,
            "PATCH",
            &fixture.admin,
            &format!("/api/v1/mounts/{id}"),
            Some(serde_json::json!({
                "name": "renamed",
                "description": "shared volume",
                "source": "/srv/shared",
                "target": "/mnt/shared",
                "read_only": false,
                "user_mountable": true,
            })),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
    }

    let page = domain_audit::AuditRepository::query(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminMountUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("audit lists");
    assert_eq!(page.entries().len(), 1);
    let changes = page.entries()[0].changes();
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    assert_eq!(find("name").previous(), Some(&serde_json::json!("shared")));
    assert_eq!(find("name").current(), Some(&serde_json::json!("renamed")));
    assert!(changes.iter().all(|change| change.field() != "source"));
}

#[tokio::test]
async fn the_mount_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    for (name, source, target) in [
        ("zeta", "/srv/zeta", "/mnt/z"),
        ("alpha", "/srv/alpha", "/mnt/a"),
    ] {
        create_mount(&fixture.app, &fixture.admin, name, source, target).await;
    }
    let names = |page: &serde_json::Value| -> Vec<String> {
        page["data"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|mount| mount["name"].as_str().expect("a name").to_owned())
            .collect()
    };

    let filtered = json(
        call(
            &fixture.app,
            "GET",
            &fixture.admin,
            "/api/v1/mounts?name=ALP",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&filtered), ["alpha"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_target = json(
        call(
            &fixture.app,
            "GET",
            &fixture.admin,
            "/api/v1/mounts?target=/mnt/z",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&by_target), ["zeta"]);

    let by_source = json(
        call(
            &fixture.app,
            "GET",
            &fixture.admin,
            "/api/v1/mounts?source=alpha",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&by_source), ["alpha"]);

    let sorted = json(
        call(
            &fixture.app,
            "GET",
            &fixture.admin,
            "/api/v1/mounts?sort=name",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&sorted), ["alpha", "zeta"]);

    let descending = json(
        call(
            &fixture.app,
            "GET",
            &fixture.admin,
            "/api/v1/mounts?sort=target&direction=desc&per_page=1&page=1",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&descending), ["zeta"]);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &fixture.app,
        "GET",
        &fixture.admin,
        "/api/v1/mounts?sort=read_only",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
