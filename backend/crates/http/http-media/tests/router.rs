//! Router tests for the media library: templates, ISOs, media groups, and
//! distributions.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_media::IsoId;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_media::router())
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

fn assert_null_field(value: &serde_json::Value, field: &str, context: &str) {
    assert!(
        value.get(field).is_some_and(serde_json::Value::is_null),
        "{context}: field `{field}` is missing or not null: {value}"
    );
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
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    if body.is_none() {
        builder = builder.header("content-type", "application/json");
    }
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
    stranger: String,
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
    harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        stranger: login(&app, "stranger@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

fn template_body(name: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "distribution": "Ubuntu",
        "version": "26.04",
        "architecture": "x86_64",
        "format": "qcow2",
        "kind": "vm",
        "source": "https://example.test/ubuntu.qcow2",
        "source_kind": "url"
    })
}

#[tokio::test]
async fn templates_are_admin_managed_and_refuse_duplicates_and_bad_fields() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(template_body("ubuntu.qcow2")),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let template = json(created).await;
    assert_eq!(template["name"], "ubuntu.qcow2");
    assert_eq!(template["status"], "pending");
    assert_eq!(template["available"], false);
    assert_eq!(template["kind"], "vm");
    assert_null_field(&template, "media_group", "no media group by default");
    let id = template["id"].as_str().expect("an id");

    let duplicate = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(template_body("ubuntu.qcow2")),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let mut bad_format = template_body("bad.qcow2");
    bad_format["format"] = "iso".into();
    assert_eq!(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/templates",
            Some(bad_format)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let mut bad_source = template_body("bad.qcow2");
    bad_source["source_kind"] = "ftp".into();
    assert_eq!(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/templates",
            Some(bad_source)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/templates",
        Some(template_body("mine.qcow2")),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let updated = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/templates/{id}"),
        Some(serde_json::json!({ "description": "LTS image" })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json(updated).await["description"], "LTS image");

    let listed = json(call(&app, "GET", &fixture.owner, "/api/v1/templates", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            "/api/v1/templates?distribution=Debian",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 0);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/templates/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn template_kinds_are_required_stored_and_filterable() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut missing_kind = template_body("missing-kind.qcow2");
    missing_kind.as_object_mut().expect("object").remove("kind");
    assert_eq!(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/templates",
            Some(missing_kind)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let mut bad_kind = template_body("bad-kind.qcow2");
    bad_kind["kind"] = "gpu".into();
    assert_eq!(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/templates",
            Some(bad_kind)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let vm = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(template_body("ubuntu.qcow2")),
    )
    .await;
    assert_eq!(vm.status(), StatusCode::CREATED);

    let mut container = template_body("alpine-rootfs.tar");
    container["kind"] = "container".into();
    container["format"] = "tar".into();
    let created_container = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(container),
    )
    .await;
    assert_eq!(created_container.status(), StatusCode::CREATED);
    assert_eq!(json(created_container).await["kind"], "container");

    let containers = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            "/api/v1/templates?kind=container",
            None,
        )
        .await,
    )
    .await;
    let containers = containers["data"].as_array().expect("a page");
    assert_eq!(containers.len(), 1);
    assert_eq!(containers[0]["name"], "alpine-rootfs.tar");
    assert_eq!(containers[0]["kind"], "container");
}

#[tokio::test]
async fn a_template_used_by_a_server_needs_force_to_delete() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/templates",
            Some(template_body("used.qcow2")),
        )
        .await,
    )
    .await;
    let id = created["id"].as_str().expect("an id");

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.set_template_id(Some(id.parse().expect("a uuid")));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/templates/{id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let forced = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/templates/{id}?force=true"),
        None,
    )
    .await;
    assert_eq!(forced.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn isos_are_personal_for_end_users_and_delete_requires_visibility() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/isos",
        Some(serde_json::json!({
            "name": "debian-13.iso",
            "distribution": "Debian",
            "architecture": "x86_64",
            "source": "https://example.test/debian.iso",
            "source_kind": "url"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let iso = json(created).await;
    assert_eq!(iso["personal"], true);
    assert_null_field(&iso, "media_group", "no media group by default");
    let id = iso["id"].as_str().expect("an id");

    let mine = json(call(&app, "GET", &fixture.owner, "/api/v1/isos", None).await).await;
    assert_eq!(mine["data"].as_array().expect("a page").len(), 1);
    assert_null_field(
        &mine["data"][0],
        "media_group",
        "no media group in the list",
    );

    let theirs = json(call(&app, "GET", &fixture.stranger, "/api/v1/isos", None).await).await;
    assert_eq!(theirs["data"].as_array().expect("a page").len(), 0);

    let hidden_delete = call(
        &app,
        "DELETE",
        &fixture.stranger,
        &format!("/api/v1/isos/{id}"),
        None,
    )
    .await;
    assert_eq!(hidden_delete.status(), StatusCode::NOT_FOUND);

    let bad_arch = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/isos",
        Some(serde_json::json!({
            "name": "weird.iso",
            "distribution": "Debian",
            "architecture": "sparc",
            "source": "https://example.test/weird.iso",
            "source_kind": "url"
        })),
    )
    .await;
    assert_eq!(bad_arch.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let all = json(call(&app, "GET", &fixture.admin, "/api/v1/isos", None).await).await;
    assert_eq!(all["data"].as_array().expect("a page").len(), 1);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/isos/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_iso_attached_to_a_server_cannot_be_deleted() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/isos",
            Some(serde_json::json!({
                "name": "rescue.iso",
                "distribution": "Debian",
                "architecture": "x86_64",
                "source": "https://example.test/rescue.iso",
                "source_kind": "url"
            })),
        )
        .await,
    )
    .await;
    let id: IsoId = created["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a uuid");

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.set_iso_id(Some(id.as_uuid()));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/isos/{id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn media_groups_and_distributions_are_admin_managed() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let group = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/media-groups",
        Some(serde_json::json!({ "name": "staff" })),
    )
    .await;
    assert_eq!(group.status(), StatusCode::CREATED);
    let group = json(group).await;
    assert_eq!(group["member_count"], 0);
    assert_null_field(&group, "artwork", "no artwork by default");
    let group_id = group["id"].as_str().expect("an id");

    let blank_group = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/media-groups",
        Some(serde_json::json!({ "name": " " })),
    )
    .await;
    assert_eq!(blank_group.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused_group = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/media-groups",
        Some(serde_json::json!({ "name": "mine" })),
    )
    .await;
    assert_eq!(refused_group.status(), StatusCode::FORBIDDEN);

    let groups = json(call(&app, "GET", &fixture.admin, "/api/v1/media-groups", None).await).await;
    assert_eq!(groups["data"].as_array().expect("a page").len(), 1);
    let deleted_group = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/media-groups/{group_id}"),
        None,
    )
    .await;
    assert_eq!(deleted_group.status(), StatusCode::NO_CONTENT);

    let distribution = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/distributions",
        Some(serde_json::json!({
            "name": "Debian",
            "version": "13",
            "family": "linux",
            "architecture": "x86_64"
        })),
    )
    .await;
    assert_eq!(distribution.status(), StatusCode::CREATED);
    let distribution = json(distribution).await;
    assert_eq!(distribution["family"], "linux");
    let distribution_id = distribution["id"].as_str().expect("an id");

    let bad_distribution = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/distributions",
        Some(serde_json::json!({
            "name": "Debian",
            "version": "13",
            "family": "linux",
            "architecture": "sparc"
        })),
    )
    .await;
    assert_eq!(bad_distribution.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused_distribution = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/distributions",
        Some(serde_json::json!({
            "name": "Debian",
            "version": "13",
            "family": "linux",
            "architecture": "x86_64"
        })),
    )
    .await;
    assert_eq!(refused_distribution.status(), StatusCode::FORBIDDEN);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/distributions", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/distributions/{distribution_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn refreshing_a_node_media_records_what_it_reports() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(serde_json::json!({
            "name": "alpine-3.22.qcow2",
            "distribution": "alpine",
            "version": "3.22",
            "architecture": "x86_64",
            "format": "qcow2",
            "kind": "vm",
            "source_kind": "url",
            "source": "https://example.test/alpine.qcow2"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/nodes/{}/media/refresh", fixture.node),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let refreshed = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/nodes/{}/media/refresh", fixture.node),
        None,
    )
    .await;
    assert_eq!(refreshed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_list_permission_reads_media_groups_but_cannot_create_them() {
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
        .grant(viewer.id(), domain_access::Permission::MediaList)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;

    let listed = call(&app, "GET", &cookie, "/api/v1/media-groups", None).await;
    assert_eq!(listed.status(), StatusCode::OK);

    let refused = call(
        &app,
        "POST",
        &cookie,
        "/api/v1/media-groups",
        Some(serde_json::json!({ "name": "mine" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn media_group_artwork_can_be_created_updated_listed_and_cleared() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/media-groups",
        Some(serde_json::json!({
            "name": "staff",
            "artwork": "https://example.test/staff.png"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    assert_eq!(created["artwork"], "https://example.test/staff.png");
    let group_id = created["id"].as_str().expect("an id");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/media-groups", None).await).await;
    assert_eq!(
        listed["data"][0]["artwork"],
        "https://example.test/staff.png"
    );

    let updated = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/media-groups/{group_id}"),
        Some(serde_json::json!({
            "name": "support",
            "artwork": "https://example.test/support.png"
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["name"], "support");
    assert_eq!(updated["artwork"], "https://example.test/support.png");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/media-groups", None).await).await;
    assert_eq!(listed["data"][0]["name"], "support");
    assert_eq!(
        listed["data"][0]["artwork"],
        "https://example.test/support.png"
    );

    let refused = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/media-groups/{group_id}"),
        Some(serde_json::json!({ "name": "mine" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let cleared = call(
        &app,
        "PUT",
        &fixture.admin,
        &format!("/api/v1/media-groups/{group_id}"),
        Some(serde_json::json!({ "name": "support" })),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared = json(cleared).await;
    assert_null_field(&cleared, "artwork", "artwork is cleared");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/media-groups", None).await).await;
    assert_null_field(&listed["data"][0], "artwork", "listed artwork is cleared");
}

#[tokio::test]
async fn media_groups_can_be_assigned_to_templates_and_isos() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let group = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/media-groups",
        Some(serde_json::json!({ "name": "staff" })),
    )
    .await;
    assert_eq!(group.status(), StatusCode::CREATED);
    let group_id = json(group).await["id"].as_str().expect("an id").to_owned();

    let mut template = template_body("ubuntu.qcow2");
    template["media_group"] = group_id.clone().into();
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/templates",
        Some(template),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let template = json(created).await;
    assert_eq!(template["media_group"], group_id.as_str());
    let template_id = template["id"].as_str().expect("an id");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/templates", None).await).await;
    assert_eq!(listed["data"][0]["media_group"], group_id.as_str());

    let cleared = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/templates/{template_id}"),
        Some(serde_json::json!({ "media_group": "" })),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared = json(cleared).await;
    assert_null_field(&cleared, "media_group", "media group is cleared");
    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/templates", None).await).await;
    assert_null_field(
        &listed["data"][0],
        "media_group",
        "listed media group is cleared",
    );

    let set = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/templates/{template_id}"),
        Some(serde_json::json!({ "media_group": group_id })),
    )
    .await;
    assert_eq!(set.status(), StatusCode::OK);
    let set = json(set).await;
    assert_eq!(set["media_group"], group_id.as_str());

    let unchanged = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/templates/{template_id}"),
        Some(serde_json::json!({ "description": "keeps the group" })),
    )
    .await;
    assert_eq!(unchanged.status(), StatusCode::OK);
    assert_eq!(json(unchanged).await["media_group"], group_id.as_str());

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/isos",
        Some(serde_json::json!({
            "name": "debian-13.iso",
            "distribution": "Debian",
            "architecture": "x86_64",
            "source": "https://example.test/debian.iso",
            "source_kind": "url",
            "media_group": group_id
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let iso = json(created).await;
    assert_eq!(iso["media_group"], group_id.as_str());

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/isos", None).await).await;
    assert_eq!(listed["data"][0]["media_group"], group_id.as_str());
}
