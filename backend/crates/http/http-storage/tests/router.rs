//! Router tests for storage: pools, storage servers, volumes, disks, orphans,
//! and node health.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use domain_storage::OrphanedDiskId;
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_storage::router())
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

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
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

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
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
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

#[tokio::test]
async fn pools_are_admin_managed_and_refuse_unknown_kinds() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/pools",
        Some(serde_json::json!({
            "name": "local-zfs",
            "kind": "zfs",
            "path": "rpool"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    assert_eq!(pool["name"], "local-zfs");
    assert_eq!(pool["kind"], "zfs");
    let id = pool["id"].as_str().expect("an id");

    let bad_kind = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/pools",
        Some(serde_json::json!({
            "name": "weird",
            "kind": "nfs",
            "path": "/srv"
        })),
    )
    .await;
    assert_eq!(bad_kind.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let blank = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/pools",
        Some(serde_json::json!({
            "name": " ",
            "kind": "file",
            "path": "/srv"
        })),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/storage/pools",
        Some(serde_json::json!({
            "name": "mine",
            "kind": "file",
            "path": "/srv"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/storage/pools", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let owner_list = call(&app, "GET", &fixture.owner, "/api/v1/storage/pools", None).await;
    assert_eq!(owner_list.status(), StatusCode::FORBIDDEN);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/storage/pools/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_pool_holding_a_volume_cannot_be_deleted() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let pool = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/storage/pools",
            Some(serde_json::json!({
                "name": "local",
                "kind": "file",
                "path": "/var/lib/leaf"
            })),
        )
        .await,
    )
    .await;
    let pool_id = pool["id"].as_str().expect("an id");

    let volume = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "data",
            "size_gb": 5,
            "pool_id": pool_id,
            "format": "qcow2"
        })),
    )
    .await;
    assert_eq!(volume.status(), StatusCode::CREATED);

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/storage/pools/{pool_id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn storage_servers_are_admin_managed() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/servers",
        Some(serde_json::json!({
            "name": "backup-nas",
            "kind": "ssh",
            "address": "10.0.0.20"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let server = json(created).await;
    assert_eq!(server["kind"], "ssh");
    assert_eq!(server["has_credentials"], false);

    let bad_kind = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/servers",
        Some(serde_json::json!({
            "name": "weird",
            "kind": "ftp",
            "address": "10.0.0.20"
        })),
    )
    .await;
    assert_eq!(bad_kind.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/storage/servers",
        Some(serde_json::json!({
            "name": "mine",
            "kind": "ssh",
            "address": "10.0.0.20"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let listed =
        json(call(&app, "GET", &fixture.admin, "/api/v1/storage/servers", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the volume scenario covers creation, resize, attach, detach, and deletion"
)]
async fn volumes_resize_attach_and_detach_through_the_domain_rules() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let pool = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/storage/pools",
            Some(serde_json::json!({
                "name": "local",
                "kind": "file",
                "path": "/var/lib/leaf"
            })),
        )
        .await,
    )
    .await;
    let pool_id = pool["id"].as_str().expect("an id");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "data",
            "size_gb": 5,
            "pool_id": pool_id,
            "format": "raw"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let volume = json(created).await;
    assert_eq!(volume["size_gb"], 5);
    assert!(volume["server_id"].is_null());
    let volume_id = volume["id"].as_str().expect("an id");

    let bad_format = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "weird",
            "size_gb": 5,
            "pool_id": pool_id,
            "format": "vmdk"
        })),
    )
    .await;
    assert_eq!(bad_format.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let zero = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "empty",
            "size_gb": 0,
            "pool_id": pool_id,
            "format": "raw"
        })),
    )
    .await;
    assert_eq!(zero.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let duplicate = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "data",
            "size_gb": 5,
            "pool_id": pool_id,
            "format": "raw"
        })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let shrunk = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/resize"),
        Some(serde_json::json!({ "size_gb": 3 })),
    )
    .await;
    assert_eq!(shrunk.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let resized = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/resize"),
        Some(serde_json::json!({ "size_gb": 10 })),
    )
    .await;
    assert_eq!(resized.status(), StatusCode::OK);
    assert_eq!(json(resized).await["size_gb"], 10);

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.mark_running().expect("provisioning starts");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let hot_plug = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/attach"),
        Some(serde_json::json!({ "server_id": server_id, "hot_plug": true })),
    )
    .await;
    assert_eq!(hot_plug.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let attached = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/attach"),
        Some(serde_json::json!({ "server_id": server_id })),
    )
    .await;
    assert_eq!(attached.status(), StatusCode::OK);
    assert_eq!(json(attached).await["server_id"], server_id);

    let attached_resize = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/resize"),
        Some(serde_json::json!({ "size_gb": 20 })),
    )
    .await;
    assert_eq!(attached_resize.status(), StatusCode::CONFLICT);

    let attached_delete = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}"),
        None,
    )
    .await;
    assert_eq!(attached_delete.status(), StatusCode::CONFLICT);

    let server_volumes = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/volumes?per_page=1&sort=name&direction=desc"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(server_volumes["data"].as_array().expect("a list").len(), 1);
    assert_eq!(server_volumes["meta"]["per_page"], 1);
    assert_eq!(server_volumes["meta"]["total"], 1);

    let refused_detach = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/detach"),
        Some(serde_json::json!({ "hot_unplug": false })),
    )
    .await;
    assert_eq!(refused_detach.status(), StatusCode::CONFLICT);

    let detached = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}/detach"),
        Some(serde_json::json!({ "hot_unplug": true })),
    )
    .await;
    assert_eq!(detached.status(), StatusCode::OK);
    assert!(json(detached).await["server_id"].is_null());

    let deleted = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/volumes/{volume_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_stranger_cannot_see_another_users_server_volumes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    fixture
        .harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    let stranger = login(&app, "stranger@example.com", "pw").await;

    let record = server(fixture.owner_id, fixture.node, "web");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let path = format!("/api/v1/servers/{}/volumes", record.id());

    assert_eq!(
        call(&app, "GET", &stranger, &path, None).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&app, "GET", &fixture.owner, &path, None)
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn node_capacity_and_health_report_unsupported_when_the_node_lacks_them() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = fixture.node;

    let capacity = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/storage/nodes/{node}/capacity"),
        None,
    )
    .await;
    assert_eq!(capacity.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let health = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/storage/nodes/{node}/health"),
        None,
    )
    .await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(
        json(health).await,
        serde_json::json!({ "smart": [], "raid": [] })
    );

    let refresh = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/storage/nodes/{node}/health"),
        None,
    )
    .await;
    assert_eq!(refresh.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let orphans =
        json(call(&app, "GET", &fixture.admin, "/api/v1/storage/orphans", None).await).await;
    assert_eq!(orphans["data"].as_array().expect("a page").len(), 0);

    let unknown = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/storage/orphans/{}", OrphanedDiskId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let malformed = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/storage/nodes/not-a-node/capacity",
        None,
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

    let refused = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/storage/nodes/{node}/health"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_list_permission_reads_pools_but_cannot_create_them() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let viewer = fixture
        .harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(viewer.id(), domain_access::Permission::StorageList)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;

    let listed = call(&app, "GET", &cookie, "/api/v1/storage/pools", None).await;
    assert_eq!(listed.status(), StatusCode::OK);

    let refused = call(
        &app,
        "POST",
        &cookie,
        "/api/v1/storage/pools",
        Some(serde_json::json!({
            "name": "mine",
            "kind": "file",
            "path": "/srv"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn node_pool_routes_create_update_and_delete_through_the_node() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/storage/nodes/{}/pools", fixture.node);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        &base,
        Some(serde_json::json!({
            "name": "fast",
            "driver": "dir",
            "source": { "kind": "directory", "path": "/data/fast" }
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool = json(created).await;
    assert_eq!(pool["name"], "fast");
    assert_eq!(pool["kind"], "file");
    assert_eq!(pool["path"], "/data/fast");
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "pool_create:fast:dir"),
        "{:?}",
        fixture.harness.gateway.calls()
    );

    let updated = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("{base}/fast"),
        Some(serde_json::json!({
            "source": { "kind": "directory", "path": "/data/moved" },
            "configuration": { "size": "20GiB" }
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json(updated).await["path"], "/data/moved");

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("{base}/fast"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "pool_delete:fast"),
        "{:?}",
        fixture.harness.gateway.calls()
    );
}

#[tokio::test]
async fn node_pool_create_reports_an_unreachable_node_without_creating_anything() {
    let fixture = fixture().await;
    fixture.harness.gateway.refuse("node unreachable");
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/storage/nodes/{}/pools", fixture.node),
        Some(serde_json::json!({
            "name": "fast",
            "driver": "dir",
            "source": { "kind": "directory", "path": "/data/fast" }
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/storage/pools", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 0);
}

#[tokio::test]
async fn node_pool_delete_refuses_a_pool_holding_volumes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/storage/nodes/{}/pools", fixture.node);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        &base,
        Some(serde_json::json!({
            "name": "fast",
            "driver": "dir",
            "source": { "kind": "directory", "path": "/data/fast" }
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let pool_id = json(created).await["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let volume = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/volumes",
        Some(serde_json::json!({
            "name": "data",
            "size_gb": 1,
            "pool_id": pool_id,
            "format": "raw"
        })),
    )
    .await;
    assert_eq!(volume.status(), StatusCode::CREATED);

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("{base}/fast"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert!(
        !fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("pool_delete:")),
        "{:?}",
        fixture.harness.gateway.calls()
    );
}
