//! Router tests: owner-only visibility, refused strangers, power actions, and a
//! real WebSocket round trip for the stats stream and the console.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{ServerPermissionSet, Subuser, SubuserId, SubuserRepository};
use domain_eggs::{
    Egg, EggRepository as _, EggSpec, EggVariable, EggVariableRepository as _, VariableSpec,
};
use domain_media::IsoRepository;
use domain_nodes::NodeRepository;
use domain_servers::{
    NewScheduleTask, ScheduleTask, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use futures::{SinkExt, StreamExt};
use http_core::testing::Harness;
use leaf_kernel::id::{
    EggId, EggVariableId, NodeId, OrganizationId, ScheduleTaskId, ServerId, UserId,
};
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

/// The app as `bins/api` assembles it.
fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_servers::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn set_rate_limit(
    harness: &Harness,
    action: domain_settings::RateLimitActionSetting,
    limit: u32,
) {
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        action,
        domain_settings::RateLimitSetting::new(limit, 60).expect("valid"),
    );
    harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            rate_limits: Some(limits),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    harness
        .state
        .apply_panel_settings(&harness.state.settings.current_panel_settings())
        .expect("applied");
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

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

/// A running server with a provider id, as provisioning leaves it.
fn provisioned(owner: ServerOwner, node: NodeId, name: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        owner,
        node,
        name.to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("a provisioning server runs");

    server
}

/// Two accounts, one node, and one server owned by the first account.
struct Fixture {
    harness: Harness,
    node: NodeId,
    admin: String,
    owner: String,
    owner_id: UserId,
    stranger: String,
    server: ServerId,
}

async fn fixture() -> Fixture {
    // The fake gateway answers for exactly one node, so the node the test
    // registers is the one the harness was built for.
    let node_id = NodeId::new();
    let harness = Harness::new(node_id);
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

    let node = domain_nodes::Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");

    let allocation = domain_servers::Allocation::new(
        leaf_kernel::id::AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("a valid address"),
        65500,
    );
    harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");

    let server = provisioned(ServerOwner::User(owner.id()), node.id(), "mine");
    harness.servers.create(&server).await.expect("stored");

    Fixture {
        node: node.id(),
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        stranger: login(&app, "stranger@example.com", "pw").await,
        server: server.id(),
        harness,
    }
}

/// Serve the router on a free port, for the WebSocket tests that need a real
/// connection: an upgrade handler never runs under `oneshot`.
async fn serve(harness: &Harness) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let app = app(harness);

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    address
}

async fn connect(
    address: SocketAddr,
    path: &str,
    cookie: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let request = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
        format!("ws://{address}{path}"),
    )
    .expect("a websocket request");
    let mut request = request;
    request
        .headers_mut()
        .insert("cookie", cookie.parse().expect("a valid cookie header"));

    tokio_tungstenite::connect_async(request)
        .await
        .expect("the upgrade succeeds")
        .0
}

#[tokio::test]
async fn the_owner_lists_only_their_servers() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");

    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["name"], "mine");
}

#[tokio::test]
async fn a_stranger_reading_a_server_gets_404() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_power_action_is_accepted_and_appears_in_the_history() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"stop"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let history = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/power-actions?status=requested&per_page=1&sort=action&direction=desc",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(history.status(), StatusCode::OK);

    let body = axum::body::to_bytes(history.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let records: serde_json::Value = serde_json::from_slice(&body).expect("a history document");

    assert_eq!(records["data"][0]["action"], "stop", "{records}");
    assert_eq!(records["data"][0]["status"], "requested", "{records}");
    assert_eq!(records["meta"]["page"], 1);
    assert_eq!(records["meta"]["per_page"], 1);
    assert_eq!(records["meta"]["total"], 1);
}

#[tokio::test]
async fn an_action_outside_the_set_is_422() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"explode"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .expect("a problem document"),
        "application/problem+json"
    );
}

#[tokio::test]
async fn creating_a_server_returns_202_and_enqueues_provisioning() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"second","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let enqueued = fixture.harness.jobs.enqueued();
    assert_eq!(enqueued.len(), 1, "{enqueued:?}");
    assert!(matches!(
        enqueued[0],
        domain_servers::job::Job::Provision { .. }
    ));
}

#[tokio::test]
async fn creating_a_game_server_requires_and_stores_egg_variables() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let egg = Egg::new(
        EggId::new(),
        EggSpec {
            name: "Paper".to_owned(),
            identifier: "paper".to_owned(),
            author: "support".to_owned(),
            description: "Minecraft server".to_owned(),
            docker_images: vec!["ghcr.io/example/java:21".to_owned()],
            startup_commands: vec!["java -jar server.jar".to_owned()],
            ..EggSpec::default()
        },
    )
    .expect("a valid egg");
    fixture.harness.eggs.create(&egg).await.expect("stored");
    let variable = EggVariable::new(
        EggVariableId::new(),
        egg.id(),
        VariableSpec {
            name: "User Agent".to_owned(),
            env_variable: "USER_AGENT".to_owned(),
            rules: vec!["required".to_owned()],
            ..VariableSpec::default()
        },
    )
    .expect("a valid variable");
    fixture
        .harness
        .egg_variables
        .create(&variable)
        .await
        .expect("stored");

    let missing = format!(
        r#"{{"node_id":"{}","name":"paper-1","kind":"game","cores":1,"memory_mb":512,"disk_gb":5,"image":"ghcr.io/example/java:21","egg_id":"{}"}}"#,
        fixture.node,
        egg.id()
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(missing))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fixture.harness.jobs.enqueued(), Vec::new());

    let provided = format!(
        r#"{{"node_id":"{}","name":"paper-2","kind":"game","cores":1,"memory_mb":512,"disk_gb":5,"image":"ghcr.io/example/java:21","egg_id":"{}","egg_variables":{{"USER_AGENT":"leaf/1.0"}}}}"#,
        fixture.node,
        egg.id()
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(provided))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    let id: ServerId = view["id"]
        .as_str()
        .expect("an id")
        .parse()
        .expect("a server id");
    let stored = fixture
        .harness
        .state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .expect("reads")
        .expect("the server exists");
    assert_eq!(stored.variable_value("USER_AGENT"), Some("leaf/1.0"));
}

#[tokio::test]
async fn creating_a_server_with_a_hostname_stores_it() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"named","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","hostname":"web-1.example.com"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    assert_eq!(view["hostname"], "web-1.example.com", "{view}");
}

#[tokio::test]
async fn creating_a_server_with_an_invalid_hostname_is_422() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"bad","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","hostname":"-bad.example.com"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        fixture.harness.jobs.enqueued(),
        Vec::<domain_servers::job::Job>::new()
    );
}

#[tokio::test]
async fn an_organization_owner_creates_a_server_owned_by_the_organization() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"shared","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","organization_id":"{org}"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    assert_eq!(view["owner_type"], "organization", "{view}");
    assert_eq!(view["organization_id"], org.to_string(), "{view}");
}

#[tokio::test]
async fn creating_a_server_for_an_organization_without_management_is_forbidden() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"taken","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","organization_id":"{org}"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.stranger)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        fixture.harness.jobs.enqueued(),
        Vec::<domain_servers::job::Job>::new()
    );
}

#[tokio::test]
async fn creating_a_server_without_an_image_or_template_is_rejected() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"empty","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":""}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        fixture.harness.jobs.enqueued(),
        Vec::<domain_servers::job::Job>::new()
    );
}

#[tokio::test]
async fn creating_a_server_with_a_template_of_another_kind_is_rejected() {
    let fixture = fixture().await;
    let template = available_template(&fixture.harness, domain_media::TemplateKind::Vm).await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"wrong-template","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"","template_id":"{}"}}"#,
        fixture.node, template
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn creating_a_container_with_a_container_template_is_accepted() {
    let fixture = fixture().await;
    let template =
        available_template(&fixture.harness, domain_media::TemplateKind::Container).await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"right-template","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"","template_id":"{}"}}"#,
        fixture.node, template
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    assert_eq!(view["image"], "alpine-3.22");
}

/// Register a template; its URL source makes the fake node confirm it.
async fn available_template(harness: &Harness, kind: domain_media::TemplateKind) -> uuid::Uuid {
    let template = harness
        .state
        .media
        .create_template(app_media::NewTemplate {
            name: "alpine-3.22".to_owned(),
            distribution: "Alpine".to_owned(),
            version: "3.22".to_owned(),
            variant: String::new(),
            architecture: domain_media::Architecture::X86_64,
            format: domain_media::TemplateFormat::Tar,
            kind,
            source: domain_media::MediaSource::url(
                "https://example.test/alpine-3.22.tar".to_owned(),
            )
            .expect("valid url"),
            download_mode: domain_media::TemplateDownloadMode::AllNodes,
            description: String::new(),
            media_group: None,
        })
        .await
        .expect("template created");
    template.id().as_uuid()
}

#[tokio::test]
async fn creating_a_server_from_a_dynamic_incus_template_uses_the_catalog_alias() {
    let fixture = fixture().await;
    let template = fixture
        .harness
        .state
        .media
        .create_template(app_media::NewTemplate {
            name: "debian-12-cloud".to_owned(),
            distribution: "Debian".to_owned(),
            version: "12".to_owned(),
            variant: "cloud".to_owned(),
            architecture: domain_media::Architecture::X86_64,
            format: domain_media::TemplateFormat::Tar,
            kind: domain_media::TemplateKind::Container,
            source: domain_media::MediaSource::incus("debian/12/cloud".to_owned())
                .expect("valid alias"),
            download_mode: domain_media::TemplateDownloadMode::Dynamic,
            description: String::new(),
            media_group: None,
        })
        .await
        .expect("template created");
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"dynamic-template","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"","template_id":"{}"}}"#,
        fixture.node,
        template.id().as_uuid()
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    assert_eq!(view["image"], "images:debian/12/cloud");
    assert!(
        !fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("download_media")),
        "{:?}",
        fixture.harness.gateway.calls()
    );
}

#[tokio::test]
async fn creating_a_server_from_an_all_nodes_template_requires_node_availability() {
    let fixture = fixture().await;
    let template = fixture
        .harness
        .state
        .media
        .create_template(app_media::NewTemplate {
            name: "local-alpine.tar".to_owned(),
            distribution: "Alpine".to_owned(),
            version: "3.22".to_owned(),
            variant: String::new(),
            architecture: domain_media::Architecture::X86_64,
            format: domain_media::TemplateFormat::Tar,
            kind: domain_media::TemplateKind::Container,
            source: domain_media::MediaSource::file(
                "/var/lib/leaf/templates/local-alpine.tar".to_owned(),
            )
            .expect("valid file"),
            download_mode: domain_media::TemplateDownloadMode::AllNodes,
            description: String::new(),
            media_group: None,
        })
        .await
        .expect("template created");
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"local-template","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"","template_id":"{}"}}"#,
        fixture.node,
        template.id().as_uuid()
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn addresses_are_allocated_on_create_and_visible_to_the_owner() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"with-ipv6","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","ipv6":true}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let created = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let created: serde_json::Value = serde_json::from_slice(&created).expect("a view");
    let id = created["id"].as_str().expect("a server id");

    let listed = send(
        &app,
        Request::builder()
            .method("GET")
            .uri(format!("/api/v1/servers/{id}/addresses"))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed_body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value =
        serde_json::from_slice(&listed_body).expect("a page of addresses");
    let addresses = page["data"].as_array().expect("addresses");
    assert!(
        addresses.iter().any(|address| address["ipv6"] == true),
        "{addresses:?}"
    );
    assert!(
        addresses
            .iter()
            .any(|address| address["primary"] == true && address["ipv6"] == false),
        "{addresses:?}"
    );

    let filtered = send(
        &app,
        Request::builder()
            .method("GET")
            .uri(format!(
                "/api/v1/servers/{id}/addresses?ipv6=true&per_page=1&sort=address&direction=desc"
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let filtered = axum::body::to_bytes(filtered.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let filtered: serde_json::Value = serde_json::from_slice(&filtered).expect("a page");
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["ipv6"], true);
    assert_eq!(filtered["meta"]["total"], 1);

    let stranger = send(
        &app,
        Request::builder()
            .method("GET")
            .uri(format!("/api/v1/servers/{id}/addresses"))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
}

async fn store_iso(harness: &Harness, node: NodeId, name: &str, size: u64) -> domain_media::Iso {
    let mut iso = domain_media::Iso::new(
        domain_media::IsoId::new(),
        name.to_owned(),
        domain_media::MediaSource::url(format!("https://example.test/{name}"))
            .expect("a valid url"),
        "Linux".to_owned(),
        domain_media::Architecture::X86_64,
    )
    .expect("a valid iso");
    iso.confirm_on(node, size);
    harness.isos.create(&iso).await.expect("the iso is stored");
    iso
}

async fn post_iso(app: &Router, fixture: &Fixture, iso: domain_media::IsoId) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/iso", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"iso_id":"{iso}","slot":"primary"}}"#
            )))
            .expect("a valid request"),
    )
    .await
}

#[tokio::test]
async fn attaching_and_detaching_an_iso_through_the_cdrom_slot() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let iso = store_iso(&fixture.harness, fixture.node, "debian.iso", 1_024).await;

    let attached = post_iso(&app, &fixture, iso.id()).await;
    let status = attached.status();
    let body = axum::body::to_bytes(attached.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a view");
    assert_eq!(
        view["advanced"]["cdrom_primary"],
        iso.id().to_string(),
        "{view}"
    );

    let detached = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/servers/{}/iso", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"slot":"primary"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(detached.status(), StatusCode::OK);
    let detached_body = axum::body::to_bytes(detached.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&detached_body).expect("a view");
    assert_eq!(view["advanced"]["cdrom_primary"], serde_json::Value::Null);
}

#[tokio::test]
async fn an_unknown_or_occupied_iso_slot_is_refused() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let first = store_iso(&fixture.harness, fixture.node, "debian.iso", 1_024).await;
    let second = store_iso(&fixture.harness, fixture.node, "ubuntu.iso", 2_048).await;

    let unknown = post_iso(&app, &fixture, domain_media::IsoId::new()).await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let attached = post_iso(&app, &fixture, first.id()).await;
    assert_eq!(attached.status(), StatusCode::OK);
    let occupied = post_iso(&app, &fixture, second.id()).await;
    assert_eq!(occupied.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_owner_receives_stats_frames() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/stats/stream", fixture.server),
        &fixture.owner,
    )
    .await;

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("a frame arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    let Message::Text(text) = frame else {
        panic!("expected text, got {frame:?}");
    };
    let stats: serde_json::Value = serde_json::from_str(&text).expect("a stats document");

    assert_eq!(stats["memory_limit_mb"], 1024, "{stats}");
    assert_eq!(stats["cpu_centi"], 25, "{stats}");
    assert_eq!(
        stats["disk_used_bytes"],
        2_u64 * 1024 * 1024 * 1024,
        "{stats}"
    );
    assert_eq!(stats["rx_bytes"], 4096, "{stats}");
    assert_eq!(stats["tx_bytes"], 2048, "{stats}");
}

#[tokio::test]
async fn the_console_echoes_what_the_owner_types() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    socket
        .send(Message::Text("echo me".into()))
        .await
        .expect("the frame is sent");

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    assert_eq!(frame, Message::Binary(b"echo me".to_vec().into()));
}

#[tokio::test]
async fn the_console_replays_recent_output_to_a_new_connection() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut first = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    first
        .send(Message::Text("remember me".into()))
        .await
        .expect("the frame is sent");
    let frame = tokio::time::timeout(Duration::from_secs(5), first.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(frame, Message::Binary(b"remember me".to_vec().into()));
    drop(first);

    let mut second = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    let frame = tokio::time::timeout(Duration::from_secs(5), second.next())
        .await
        .expect("the scrollback arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(frame, Message::Binary(b"remember me".to_vec().into()));
}

#[tokio::test]
async fn a_stranger_cannot_open_the_console() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &fixture.stranger)
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_owner_sets_a_supported_keymap_and_reads_it_back() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let set = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/servers/{}/vnc/keymap", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"keymap":"de-de"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(set.status(), StatusCode::OK);
    let body = axum::body::to_bytes(set.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let keymap: serde_json::Value = serde_json::from_slice(&body).expect("a keymap document");
    assert_eq!(keymap["keymap"], "de-de", "{keymap}");

    let read = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/vnc/keymap", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    let body = axum::body::to_bytes(read.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let keymap: serde_json::Value = serde_json::from_slice(&body).expect("a keymap document");
    assert_eq!(keymap["keymap"], "de-de", "{keymap}");
}

#[tokio::test]
async fn an_unsupported_keymap_is_422() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/servers/{}/vnc/keymap", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"keymap":"klingon"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_vnc_password_is_stored_encrypted_and_never_returned() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let set = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(format!("/api/v1/servers/{}/vnc/password", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"password":"s3cret"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(set.status(), StatusCode::OK);
    let body = axum::body::to_bytes(set.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let text = String::from_utf8_lossy(&body);
    assert!(!text.contains("s3cret"), "password leaked: {text}");

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("stored")
        .expect("exists");
    assert_eq!(stored.vnc_password_ciphertext(), Some("terc3s"));
}

#[tokio::test]
async fn opening_a_vnc_session_on_a_running_vm_records_it() {
    let node_id = NodeId::new();
    let harness = Harness::new(node_id);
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
    let node = domain_nodes::Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner.id()),
        node_id,
        "vm".to_owned(),
        ServerKind::Vm,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-vm".to_owned()));
    server.mark_running().expect("running");
    harness.servers.create(&server).await.expect("stored");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let opened = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/vnc/sessions", server.id()))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::OK);

    let listed = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/console-sessions?per_page=1&sort=started_at&direction=desc",
                server.id()
            ))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let sessions: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    let items = sessions["data"].as_array().expect("an array");
    assert_eq!(items.len(), 1, "{sessions}");
    assert_eq!(items[0]["keymap"], "en-us", "{sessions}");
    assert_eq!(items[0]["port"], 5900, "{sessions}");
    assert_eq!(sessions["meta"]["per_page"], 1);
    assert_eq!(sessions["meta"]["total"], 1);
}

async fn lifecycle_call(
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

async fn lifecycle_json(response: Response) -> serde_json::Value {
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    serde_json::from_slice(&body).expect("a JSON document")
}

struct Lifecycle {
    harness: Harness,
    app: Router,
    admin: String,
    owner: String,
    server: ServerId,
    node: NodeId,
}

async fn lifecycle_fixture() -> Lifecycle {
    let node_id = NodeId::new();
    let harness = Harness::new(node_id);
    let app = app(&harness);
    let admin_account = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin_account.id()).await;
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
    let node = domain_nodes::Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let server = provisioned(ServerOwner::User(owner.id()), node.id(), "mine");
    harness.servers.create(&server).await.expect("stored");
    let admin = login(&app, "admin@example.com", "pw").await;
    let owner = login(&app, "owner@example.com", "pw").await;
    Lifecycle {
        harness,
        app,
        admin,
        owner,
        server: server.id(),
        node: node.id(),
    }
}

#[tokio::test]
async fn notes_tags_self_shutdown_and_lock_follow_the_domain_rules() {
    let lifecycle = lifecycle_fixture().await;
    let app = &lifecycle.app;
    let path = format!("/api/v1/servers/{}", lifecycle.server);

    let notes = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/notes"),
        Some(serde_json::json!({ "notes": "prod", "tags": ["web", "prod"] })),
    )
    .await;
    assert_eq!(notes.status(), StatusCode::OK);
    let notes = lifecycle_json(notes).await;
    assert_eq!(notes["notes"], "prod");
    assert_eq!(notes["tags"].as_array().expect("tags").len(), 2);

    let blank_tag = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/notes"),
        Some(serde_json::json!({ "tags": [" "] })),
    )
    .await;
    assert_eq!(blank_tag.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let shutdown = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/self-shutdown"),
        Some(serde_json::json!({ "hour": 4, "minute": 30 })),
    )
    .await;
    assert_eq!(shutdown.status(), StatusCode::OK);
    assert_eq!(lifecycle_json(shutdown).await["self_shutdown"]["hour"], 4);

    let half = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/self-shutdown"),
        Some(serde_json::json!({ "hour": 4 })),
    )
    .await;
    assert_eq!(half.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let owner_lock = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/lock"),
        Some(serde_json::json!({ "locked": true })),
    )
    .await;
    assert_eq!(owner_lock.status(), StatusCode::FORBIDDEN);

    let locked = lifecycle_call(
        app,
        "PUT",
        &lifecycle.admin,
        &format!("{path}/lock"),
        Some(serde_json::json!({ "locked": true })),
    )
    .await;
    assert_eq!(locked.status(), StatusCode::OK);
    assert_eq!(lifecycle_json(locked).await["locked"], true);

    let locked_shutdown = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/self-shutdown"),
        Some(serde_json::json!({ "hour": 5, "minute": 0 })),
    )
    .await;
    assert_eq!(locked_shutdown.status(), StatusCode::CONFLICT);

    let stranger = login(app, "stranger@example.com", "pw").await;
    let invisible = lifecycle_call(
        app,
        "PUT",
        &stranger,
        &format!("{path}/notes"),
        Some(serde_json::json!({ "notes": "stolen" })),
    )
    .await;
    assert_eq!(invisible.status(), StatusCode::NOT_FOUND);

    let unlocked = lifecycle_call(
        app,
        "PUT",
        &lifecycle.admin,
        &format!("{path}/lock"),
        Some(serde_json::json!({ "locked": false })),
    )
    .await;
    assert_eq!(unlocked.status(), StatusCode::OK);
    assert_eq!(lifecycle_json(unlocked).await["locked"], false);
}

#[tokio::test]
async fn configuration_is_administrator_only_and_suspension_allows_owner() {
    let lifecycle = lifecycle_fixture().await;
    let app = &lifecycle.app;
    let path = format!("/api/v1/servers/{}", lifecycle.server);

    let configuration = lifecycle_call(
        app,
        "PUT",
        &lifecycle.admin,
        &format!("{path}/configuration"),
        Some(serde_json::json!({
            "boot_order": ["disk", "cdrom"],
            "cpu_mode": "host-passthrough",
            "disk_cache": "writeback",
            "io_mode": "threads",
            "iops_limit": 500,
            "mac_anti_spoofing": true
        })),
    )
    .await;
    assert_eq!(configuration.status(), StatusCode::OK);
    let configuration = lifecycle_json(configuration).await;
    assert_eq!(configuration["advanced"]["boot_order"][0], "disk");
    assert_eq!(configuration["advanced"]["iops_limit"], 500);
    assert_eq!(configuration["advanced"]["mac_anti_spoofing"], true);

    let owner_configuration = lifecycle_call(
        app,
        "PUT",
        &lifecycle.owner,
        &format!("{path}/configuration"),
        Some(serde_json::json!({ "io_mode": "native" })),
    )
    .await;
    assert_eq!(owner_configuration.status(), StatusCode::FORBIDDEN);

    let bad_configuration = lifecycle_call(
        app,
        "PUT",
        &lifecycle.admin,
        &format!("{path}/configuration"),
        Some(serde_json::json!({ "boot_order": ["floppy"] })),
    )
    .await;
    assert_eq!(bad_configuration.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let owner_suspend = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/suspend"),
        None,
    )
    .await;
    assert_eq!(owner_suspend.status(), StatusCode::OK);
    assert_eq!(lifecycle_json(owner_suspend).await["suspended"], true);

    let owner_unsuspend = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/unsuspend"),
        None,
    )
    .await;
    assert_eq!(owner_unsuspend.status(), StatusCode::OK);
    assert_eq!(lifecycle_json(owner_unsuspend).await["suspended"], false);

    let suspend = lifecycle_call(
        app,
        "POST",
        &lifecycle.admin,
        &format!("{path}/suspend"),
        None,
    )
    .await;
    assert_eq!(suspend.status(), StatusCode::OK);
    let suspended = lifecycle_json(suspend).await;
    assert_eq!(suspended["suspended"], true);
    assert_eq!(suspended["status"], "suspended");

    let unsuspend = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/unsuspend"),
        None,
    )
    .await;
    assert_eq!(unsuspend.status(), StatusCode::OK);
    let unsuspended = lifecycle_json(unsuspend).await;
    assert_eq!(unsuspended["suspended"], false);
    assert_eq!(unsuspended["status"], "stopped");
}

#[expect(
    clippy::too_many_lines,
    reason = "the lifecycle scenario covers rebuild, resize, clone, and rescue in one flow"
)]
#[tokio::test]
async fn rebuild_resize_clone_and_rescue_enqueue_or_refuse_by_capability() {
    let lifecycle = lifecycle_fixture().await;
    let app = &lifecycle.app;
    let path = format!("/api/v1/servers/{}", lifecycle.server);

    let short_password = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/rebuild"),
        Some(serde_json::json!({ "template": "alpine", "root_password": "short" })),
    )
    .await;
    assert_eq!(short_password.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let rebuild = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/rebuild"),
        Some(serde_json::json!({
            "template": "alpine",
            "root_password": "long-enough-password",
            "hostname": "rebuilt.example.com"
        })),
    )
    .await;
    assert_eq!(rebuild.status(), StatusCode::ACCEPTED);
    assert_eq!(lifecycle_json(rebuild).await["status"], "installing");
    assert!(
        lifecycle
            .harness
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Rebuild { .. }))
    );

    let busy = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/rebuild"),
        Some(serde_json::json!({
            "template": "alpine",
            "root_password": "long-enough-password"
        })),
    )
    .await;
    assert_eq!(busy.status(), StatusCode::CONFLICT);

    let fresh = lifecycle_fixture().await;
    let app = &fresh.app;
    let path = format!("/api/v1/servers/{}", fresh.server);

    let resize = lifecycle_call(
        app,
        "POST",
        &fresh.owner,
        &format!("{path}/resize"),
        Some(serde_json::json!({
            "cores": 4,
            "memory_mb": 2048,
            "disk_gb": 20
        })),
    )
    .await;
    assert_eq!(resize.status(), StatusCode::ACCEPTED);
    assert_eq!(lifecycle_json(resize).await["status"], "resizing");
    assert!(
        fresh
            .harness
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Resize { .. }))
    );

    let clone_fixture = lifecycle_fixture().await;
    let owner_clone = lifecycle_call(
        &clone_fixture.app,
        "POST",
        &clone_fixture.owner,
        &format!("/api/v1/servers/{}/clone", clone_fixture.server),
        Some(serde_json::json!({ "name": "clone-1" })),
    )
    .await;
    assert_eq!(owner_clone.status(), StatusCode::FORBIDDEN);

    let clone = lifecycle_call(
        &clone_fixture.app,
        "POST",
        &clone_fixture.admin,
        &format!("/api/v1/servers/{}/clone", clone_fixture.server),
        Some(serde_json::json!({ "name": "clone-1" })),
    )
    .await;
    assert_eq!(clone.status(), StatusCode::ACCEPTED);
    let clone_jobs = clone_fixture.harness.jobs.enqueued();
    assert!(
        !clone_jobs
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Provision { .. })),
        "a second create would duplicate the instance: {clone_jobs:?}"
    );

    let rescue_fixture = lifecycle_fixture().await;
    let rescue_path = format!("/api/v1/servers/{}", rescue_fixture.server);
    let rescue = lifecycle_call(
        &rescue_fixture.app,
        "POST",
        &rescue_fixture.owner,
        &format!("{rescue_path}/rescue"),
        Some(serde_json::json!({ "password": "rescue-pw" })),
    )
    .await;
    assert_eq!(rescue.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let disabled = lifecycle_call(
        &rescue_fixture.app,
        "DELETE",
        &rescue_fixture.owner,
        &format!("{rescue_path}/rescue"),
        None,
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn game_servers_reinstall_without_a_template_or_root_password() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let container_path = format!("/api/v1/servers/{}/reinstall", fixture.server);
    let container = lifecycle_call(&app, "POST", &fixture.owner, &container_path, None).await;
    assert_eq!(container.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut game = Server::new(
        ServerId::new(),
        ServerOwner::User(fixture.owner_id),
        fixture.node,
        "game".to_owned(),
        ServerKind::Game,
        spec(),
    )
    .expect("a valid server");
    game.set_provider_id(Some("fake-game".to_owned()));
    game.mark_running().expect("running");
    fixture.harness.servers.create(&game).await.expect("stored");
    let game_path = format!("/api/v1/servers/{}/reinstall", game.id());

    let stranger = lifecycle_call(&app, "POST", &fixture.stranger, &game_path, None).await;
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);

    let reinstalled = lifecycle_call(&app, "POST", &fixture.owner, &game_path, None).await;
    assert_eq!(reinstalled.status(), StatusCode::ACCEPTED);
    let body = lifecycle_json(reinstalled).await;
    assert_eq!(body["status"], "installing");
    assert_eq!(body["reinstall_count"], 1);
    assert!(
        fixture.harness.jobs.enqueued().iter().any(|job| matches!(
            job,
            domain_servers::job::Job::Rebuild {
                server_id,
                template,
                root_password,
                ..
            } if *server_id == game.id()
                && template.is_empty()
                && root_password.is_empty()
        )),
        "{:?}",
        fixture.harness.jobs.enqueued()
    );
}

#[tokio::test]
async fn migrate_and_migrate_disk_enforce_authorization_and_destination() {
    let lifecycle = lifecycle_fixture().await;
    let app = &lifecycle.app;
    let path = format!("/api/v1/servers/{}", lifecycle.server);

    let bad_target = lifecycle_call(
        app,
        "POST",
        &lifecycle.admin,
        &format!("{path}/migrate"),
        Some(serde_json::json!({ "target_node": "not-a-node" })),
    )
    .await;
    assert_eq!(bad_target.status(), StatusCode::BAD_REQUEST);

    let same_node = lifecycle_call(
        app,
        "POST",
        &lifecycle.admin,
        &format!("{path}/migrate"),
        Some(serde_json::json!({ "target_node": lifecycle.node.to_string() })),
    )
    .await;
    assert_eq!(same_node.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let owner_migrate = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/migrate"),
        Some(serde_json::json!({ "target_node": NodeId::new().to_string() })),
    )
    .await;
    assert_eq!(owner_migrate.status(), StatusCode::FORBIDDEN);

    let same_pool = lifecycle_call(
        app,
        "POST",
        &lifecycle.admin,
        &format!("{path}/migrate-disk"),
        Some(serde_json::json!({ "from_pool": "leaf", "to_pool": "leaf" })),
    )
    .await;
    assert_eq!(same_pool.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let owner_disk = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/migrate-disk"),
        Some(serde_json::json!({ "from_pool": "leaf", "to_pool": "leaf2" })),
    )
    .await;
    assert_eq!(owner_disk.status(), StatusCode::FORBIDDEN);

    let disk = lifecycle_call(
        app,
        "POST",
        &lifecycle.admin,
        &format!("{path}/migrate-disk"),
        Some(serde_json::json!({ "from_pool": "leaf", "to_pool": "leaf2" })),
    )
    .await;
    assert_eq!(disk.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let plan = lifecycle_call(
        app,
        "POST",
        &lifecycle.owner,
        &format!("{path}/plan"),
        Some(serde_json::json!({
            "plan_id": "01a28000-0000-7000-8000-000000000001",
            "cores": 1,
            "memory_mb": 512,
            "disk_gb": 5
        })),
    )
    .await;
    assert_eq!(plan.status(), StatusCode::CONFLICT);
}

async fn organization(harness: &Harness, owner: UserId, slug: &str) -> OrganizationId {
    harness
        .state
        .organizations
        .create(owner, slug, slug, None)
        .await
        .expect("the organization is created")
        .id()
}

#[tokio::test]
async fn an_organization_member_lists_the_org_server_alongside_personal_ones() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let shared = provisioned(ServerOwner::Organization(org), fixture.node, "shared");
    fixture
        .harness
        .servers
        .create(&shared)
        .await
        .expect("stored");
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");

    assert_eq!(items.len(), 2, "{page}");
    let names: Vec<&str> = items
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"mine"));
    assert!(names.contains(&"shared"));
}

#[tokio::test]
async fn an_outsider_gets_404_for_an_organization_server() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let shared = provisioned(ServerOwner::Organization(org), fixture.node, "shared");
    fixture
        .harness
        .servers
        .create(&shared)
        .await
        .expect("stored");
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", shared.id()))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_owner_transfers_a_server_to_an_organization_over_http() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/transfers", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"owner_type":"organization","owner_id":"{org}"}}"#
            )))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let view: serde_json::Value = serde_json::from_slice(&body).expect("a server document");
    assert_eq!(view["owner_type"], "organization", "{view}");
    assert_eq!(view["organization_id"], org.to_string(), "{view}");

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("lookup works")
        .expect("the server is present");
    assert_eq!(stored.owner(), ServerOwner::Organization(org));
}

#[tokio::test]
async fn an_administrator_filters_servers_by_owner_and_organization() {
    let fixture = fixture().await;
    let org = organization(&fixture.harness, fixture.owner_id, "acme").await;
    let shared = provisioned(ServerOwner::Organization(org), fixture.node, "shared");
    fixture
        .harness
        .servers
        .create(&shared)
        .await
        .expect("stored");
    let app = app(&fixture.harness);

    let all = send(
        &app,
        Request::builder()
            .uri("/api/v1/admin/servers")
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(all.status(), StatusCode::OK);
    let body = axum::body::to_bytes(all.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    assert_eq!(page["data"].as_array().expect("a list").len(), 2, "{page}");

    let by_org = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/admin/servers?organization_id={org}"))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(by_org.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["name"], "shared");

    let by_owner = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/admin/servers?owner_id={}",
                fixture.owner_id
            ))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let body = axum::body::to_bytes(by_owner.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["name"], "mine");

    let refused = send(
        &app,
        Request::builder()
            .uri("/api/v1/admin/servers")
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

async fn subuser_cookie(fixture: &Fixture, email: &str, permissions: &[&str]) -> String {
    let user = fixture
        .harness
        .state
        .auth
        .register(email, "pw")
        .await
        .expect("registers");
    let subuser = Subuser::new(
        SubuserId::new(),
        fixture.server,
        user.id(),
        ServerPermissionSet::from_names(permissions.iter().copied()),
    );
    fixture
        .harness
        .subusers
        .create(&subuser)
        .await
        .expect("stored");
    let app = app(&fixture.harness);
    login(&app, email, "pw").await
}

async fn read_access(app: &Router, cookie: &str, server: ServerId) -> serde_json::Value {
    let response = send(
        app,
        Request::builder()
            .uri(format!("/api/v1/servers/{server}/access"))
            .header("cookie", cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");

    serde_json::from_slice(&body).expect("an access document")
}

#[tokio::test]
async fn the_access_endpoint_reports_what_each_caller_may_do_on_the_server() {
    let fixture = fixture().await;
    let subuser = subuser_cookie(&fixture, "sub@example.com", &["file.read"]).await;
    let app = app(&fixture.harness);

    let owner = read_access(&app, &fixture.owner, fixture.server).await;
    assert_eq!(owner["full_access"], true, "{owner}");
    let owner_permissions = owner["permissions"].as_array().expect("a list");
    assert!(owner_permissions.contains(&"backup.read".into()), "{owner}");

    let admin = read_access(&app, &fixture.admin, fixture.server).await;
    assert_eq!(admin["full_access"], true, "{admin}");

    let limited = read_access(&app, &subuser, fixture.server).await;
    assert_eq!(limited["full_access"], false, "{limited}");
    let limited_permissions = limited["permissions"].as_array().expect("a list");
    assert!(
        limited_permissions.contains(&"file.read".into()),
        "{limited}"
    );
    assert!(
        limited_permissions.contains(&"websocket.connect".into()),
        "{limited}"
    );
    assert!(
        !limited_permissions.contains(&"backup.read".into()),
        "{limited}"
    );

    let hidden = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/access", fixture.server))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_subuser_without_control_start_is_refused_a_power_action() {
    let fixture = fixture().await;
    let cookie = subuser_cookie(&fixture, "sub@example.com", &["file.read"]).await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"start"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_subuser_with_control_restart_restarts_the_server() {
    let fixture = fixture().await;
    let cookie = subuser_cookie(&fixture, "restarter@example.com", &["control.restart"]).await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"restart"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn a_subuser_with_websocket_connect_receives_stats_frames() {
    let fixture = fixture().await;
    let cookie = subuser_cookie(&fixture, "watcher@example.com", &[]).await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/stats/stream", fixture.server),
        &cookie,
    )
    .await;

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("a frame arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    assert!(
        matches!(frame, Message::Text(_)),
        "expected text, got {frame:?}"
    );
}

#[tokio::test]
async fn a_subuser_without_console_permission_cannot_open_the_console() {
    let fixture = fixture().await;
    let cookie = subuser_cookie(&fixture, "no-console@example.com", &["file.read"]).await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &cookie)
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn console_websocket_throttles_unauthorized_callers_separately() {
    let fixture = fixture().await;
    set_rate_limit(
        &fixture.harness,
        domain_settings::RateLimitActionSetting::Websocket,
        1,
    )
    .await;
    let app = app(&fixture.harness);
    let refused = subuser_cookie(&fixture, "no-console-limit@example.com", &["file.read"]).await;
    let request = || {
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &refused)
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty())
            .expect("a valid request")
    };
    let first = send(&app, request()).await;
    assert_eq!(first.status(), StatusCode::FORBIDDEN);
    let throttled = send(&app, request()).await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = response_json(throttled).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    let address = serve(&fixture.harness).await;
    let socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    drop(socket);
}

#[tokio::test]
async fn a_subuser_with_console_permission_opens_the_console() {
    let fixture = fixture().await;
    let cookie = subuser_cookie(&fixture, "console@example.com", &["control.console"]).await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &cookie,
    )
    .await;
    socket
        .send(Message::Text("echo me".into()))
        .await
        .expect("the frame is sent");

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    assert_eq!(frame, Message::Binary(b"echo me".to_vec().into()));
}

#[tokio::test]
async fn renaming_a_server_records_activity() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"renamed"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("lists activity");
    let records = page.entries();
    let record = records
        .iter()
        .find(|record| record.event() == domain_audit::AuditEvent::ServerRename)
        .expect("a rename record");

    assert_eq!(
        record.actor().and_then(domain_audit::Actor::user_id),
        Some(fixture.owner_id)
    );
    assert_eq!(record.properties()["old"], "mine");
    assert_eq!(record.properties()["new"], "renamed");
}

#[tokio::test]
async fn server_limits_default_to_zero_quotas_and_validate_updates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"limited","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22"}}"#,
        fixture.node
    );
    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let id = server["id"].as_str().expect("id").to_owned();
    assert_eq!(server["swap_mb"], 0);
    assert_eq!(server["io_weight"], 500);
    assert_eq!(server["oom_killer"], true);
    assert_eq!(server["database_limit"], 0);
    assert_eq!(server["allocation_limit"], 0);
    assert_eq!(server["backup_limit"], 0);

    let updated = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{id}/limits"))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"swap_mb":-1,"cpu_percent":200,"database_limit":3}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(updated.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(server["swap_mb"], -1);
    assert_eq!(server["cpu_percent"], 200);
    assert_eq!(server["database_limit"], 3);

    let invalid = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{id}/limits"))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"io_weight":2000}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn description_changes_respect_the_editable_flag_and_record_activity() {
    let mut fixture = fixture().await;
    let enabled = app(&fixture.harness);

    let changed = send(
        &enabled,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"description":"primary web"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(changed.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(server["description"], "primary web");

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("lists activity");
    let records = page.entries();
    assert!(
        records
            .iter()
            .any(|record| record.event() == domain_audit::AuditEvent::ServerDescriptionUpdate)
    );

    fixture.harness.state.editable_descriptions = false;
    let disabled = app(&fixture.harness);
    let refused = send(
        &disabled,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"description":"not allowed"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn resources_return_the_latest_reading() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/resources", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let stats: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert!(stats["memory_limit_mb"].is_number());
    assert_eq!(
        stats["disk_used_bytes"],
        2_u64 * 1024 * 1024 * 1024,
        "{stats}"
    );
    assert_eq!(stats["rx_bytes"], 4096, "{stats}");
    assert_eq!(stats["tx_bytes"], 2048, "{stats}");
}

#[tokio::test]
async fn suspend_pushes_state_is_a_no_op_twice_and_refuses_during_transfer() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let suspended = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/suspend", fixture.server))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(suspended.status(), StatusCode::OK);
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls
            .iter()
            .any(|call| call == "set_suspended fake-container true")
    );

    let again = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/suspend", fixture.server))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .filter(|call| call.starts_with("set_suspended"))
            .count(),
        1
    );

    let unsuspended = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/unsuspend", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unsuspended.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(unsuspended.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(server["suspended"], false);

    let mut migrating = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    migrating.begin_migrate(NodeId::new()).expect("migrating");
    fixture
        .harness
        .servers
        .update(&migrating)
        .await
        .expect("updated");
    let refused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/suspend", fixture.server))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn force_delete_removes_the_record_when_the_node_is_unreachable() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let mut server = provisioned(ServerOwner::User(fixture.owner_id), NodeId::new(), "orphan");
    server.set_provider_id(Some("missing-instance".to_owned()));
    fixture
        .harness
        .servers
        .create(&server)
        .await
        .expect("stored");

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/servers/{}?force=true", server.id()))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert!(body["node_error"].is_string());
    assert!(
        fixture
            .harness
            .servers
            .find_by_id(server.id())
            .await
            .expect("reads")
            .is_none()
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the allocation scenario covers add, limit, edit, release, promotion, and last-allocation refusal"
)]
async fn owner_allocations_add_update_release_and_keep_one() {
    use domain_servers::{Allocation, FeatureLimits};
    use leaf_kernel::id::AllocationId as Id;

    let mut fixture = fixture().await;
    fixture.harness.state.features = http_core::ClientFeatures::new(true, true);
    let mut server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    server.set_feature_limits(FeatureLimits::new(0, 2, 0));
    fixture
        .harness
        .servers
        .update(&server)
        .await
        .expect("updated");
    for port in [25565, 25566, 25567] {
        let allocation = Allocation::new(
            Id::new(),
            fixture.node,
            "10.0.0.5".parse().expect("ip"),
            port,
        );
        fixture
            .harness
            .servers
            .create_allocation(&allocation)
            .await
            .expect("stored");
    }
    let app = app(&fixture.harness);

    let first = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(first.into_body(), 64 * 1024)
        .await
        .expect("body");
    let first: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(first["primary"], true);
    let first_id = first["id"].as_str().expect("id").to_owned();

    let second = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(second.into_body(), 64 * 1024)
        .await
        .expect("body");
    let second: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let second_id = second["id"].as_str().expect("id").to_owned();
    assert_eq!(second["primary"], false);

    let listed = send(
        &app,
        Request::builder()
            .method("GET")
            .uri(format!(
                "/api/v1/servers/{}/allocations?per_page=1&sort=port&direction=desc",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed: serde_json::Value = response_json(listed).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);
    assert_eq!(listed["meta"]["page"], 1);
    assert_eq!(listed["meta"]["per_page"], 1);
    assert_eq!(listed["meta"]["total"], 2);

    let third = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(third.status(), StatusCode::CONFLICT);

    let noted = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{first_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"notes":"primary port","show_port":false}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(noted.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(noted.into_body(), 64 * 1024)
        .await
        .expect("body");
    let noted: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(noted["notes"], "primary port");
    assert_eq!(noted["show_port"], false);
    assert_eq!(noted["address"], "10.0.0.5");

    let released = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{first_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(released.status(), StatusCode::NO_CONTENT);
    let remaining = fixture
        .harness
        .servers
        .find_allocation(second_id.parse().expect("id"))
        .await
        .expect("reads")
        .expect("exists");
    assert!(remaining.is_primary());

    let last = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{second_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(last.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn server_allocations_resolve_wildcard_ip_to_node_hostname() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId as Id;

    let fixture = fixture().await;
    let allocation = Allocation::new(
        Id::new(),
        fixture.node,
        "0.0.0.0".parse().expect("ip"),
        25565,
    );
    fixture
        .harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    fixture
        .harness
        .servers
        .bind_allocation(allocation.id(), fixture.server)
        .await
        .expect("bound");
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("GET")
            .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let listed: serde_json::Value = response_json(response).await;
    assert_eq!(listed["data"][0]["address"], "10.0.0.5:25565", "{listed}");

    let allocation_id = listed["data"][0]["id"].as_str().expect("id").to_owned();
    let hidden = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{allocation_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"show_port":false}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(hidden.status(), StatusCode::OK);
    let hidden: serde_json::Value = response_json(hidden).await;
    assert_eq!(hidden["address"], "10.0.0.5", "{hidden}");

    let aliased = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{allocation_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"alias":" play.example.com "}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(aliased.status(), StatusCode::OK);
    let aliased: serde_json::Value = response_json(aliased).await;
    assert_eq!(aliased["alias"], "play.example.com", "{aliased}");

    let cleared = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{allocation_id}",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"alias":"   "}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared: serde_json::Value = response_json(cleared).await;
    assert!(cleared["alias"].is_null(), "{cleared}");
}

#[tokio::test]
async fn client_allocation_creation_is_rate_limited_per_server() {
    use domain_servers::{Allocation, FeatureLimits};
    use leaf_kernel::id::AllocationId as Id;

    let mut fixture = fixture().await;
    fixture.harness.state.features = http_core::ClientFeatures::new(true, true);
    let mut server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    server.set_feature_limits(FeatureLimits::new(0, 3, 0));
    fixture
        .harness
        .servers
        .update(&server)
        .await
        .expect("updated");
    for port in [25565, 25566, 25567] {
        let allocation = Allocation::new(
            Id::new(),
            fixture.node,
            "10.0.0.5".parse().expect("ip"),
            port,
        );
        fixture
            .harness
            .servers
            .create_allocation(&allocation)
            .await
            .expect("stored");
    }
    set_rate_limit(
        &fixture.harness,
        domain_settings::RateLimitActionSetting::AllocationCreate,
        1,
    )
    .await;
    let app = app(&fixture.harness);
    let refused = subuser_cookie(&fixture, "no-alloc@example.com", &["file.read"]).await;
    let add = |cookie: String| {
        let app = app.clone();
        let server = fixture.server;
        async move {
            send(
                &app,
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/servers/{server}/allocations"))
                    .header("cookie", cookie)
                    .body(Body::empty())
                    .expect("a valid request"),
            )
            .await
        }
    };
    assert_eq!(add(refused.clone()).await.status(), StatusCode::FORBIDDEN);
    let throttled = add(refused).await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = response_json(throttled).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    assert_eq!(
        add(fixture.owner.clone()).await.status(),
        StatusCode::CREATED
    );
    let limited = add(fixture.owner.clone()).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[expect(
    clippy::too_many_lines,
    reason = "the metadata scenario covers lookup, icon, scripts, labels, logs, and install state"
)]
#[tokio::test]
async fn server_metadata_endpoints_cover_icons_scripts_labels_logs_and_lookup() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let get = |path: String, cookie: String| {
        let app = app.clone();
        async move {
            send(
                &app,
                Request::builder()
                    .uri(path)
                    .header("cookie", cookie)
                    .body(Body::empty())
                    .expect("a valid request"),
            )
            .await
        }
    };

    let response = get(
        format!("/api/v1/servers/{}", fixture.server),
        fixture.owner.clone(),
    )
    .await;
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let short_id = server["short_id"].as_str().expect("short id").to_owned();
    assert_eq!(short_id.len(), 8);
    assert_eq!(server["installed"], true);

    let looked_up = get(
        format!("/api/v1/servers/lookup?short_id={short_id}"),
        fixture.admin.clone(),
    )
    .await;
    assert_eq!(looked_up.status(), StatusCode::OK);

    let icon = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/icon", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"icon":"data:image/png;base64,AA=="}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(icon.status(), StatusCode::OK);
    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/servers/{}/icon", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);

    let skip = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/v1/servers/{}/skip-install-scripts",
                fixture.server
            ))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"skip":true}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(skip.status(), StatusCode::OK);

    let labels = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{}/labels", fixture.server))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"labels":{"tier":"game"}}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(labels.status(), StatusCode::OK);

    let logs = get(
        format!("/api/v1/servers/{}/install-logs", fixture.server),
        fixture.admin.clone(),
    )
    .await;
    assert_eq!(logs.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(logs.into_body(), 64 * 1024)
        .await
        .expect("body");
    let logs: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert!(
        logs["logs"]
            .as_str()
            .expect("logs")
            .contains("install output")
    );

    let uninstalled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/install-state", fixture.server))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"installed":false}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(uninstalled.status(), StatusCode::OK);
    let blocked = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"start"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn console_commands_run_record_history_and_refuse_offline_servers() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/commands", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"command":"status"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert!(body["output"].as_str().is_some());

    let history = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/commands/history?command=stat&per_page=1&sort=command",
                fixture.server
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(history.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(history.into_body(), 64 * 1024)
        .await
        .expect("body");
    let commands: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(commands["data"], serde_json::json!(["status"]));
    assert_eq!(commands["meta"]["total"], 1);

    let mut stopped = provisioned(ServerOwner::User(fixture.owner_id), fixture.node, "stopped");
    stopped.mark_stopped().expect("stopped");
    fixture
        .harness
        .servers
        .create(&stopped)
        .await
        .expect("stored");
    let offline = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/commands", stopped.id()))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"command":"status"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(offline.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn automatic_placement_selects_a_node_and_binds_a_free_allocation() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let allocation = Allocation::new(
        AllocationId::new(),
        fixture.node,
        "10.0.0.5".parse().expect("ip"),
        25565,
    );
    fixture
        .harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"auto","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let id: leaf_kernel::id::ServerId = server["id"].as_str().expect("id").parse().expect("uuid");
    let bound = fixture
        .harness
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("exists");
    assert_eq!(bound.server_id(), Some(id));

    let mut node = fixture
        .harness
        .nodes
        .find_by_id(fixture.node)
        .await
        .expect("reads")
        .expect("exists");
    node.set_capacity_details(1, 512, 5, 0, 0, 0)
        .expect("capacity");
    fixture.harness.nodes.update(&node).await.expect("updated");
    let no_capacity = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"too-big","kind":"container","cores":4,"memory_mb":4096,"disk_gb":50,"image":"images:alpine/3.22"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(no_capacity.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn creating_a_server_binds_the_chosen_allocation_and_refuses_unavailable_ones() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let lowest = fixture
        .harness
        .servers
        .list_allocations(fixture.node)
        .await
        .expect("reads")
        .into_iter()
        .find(|allocation| allocation.port() == 65500)
        .expect("the fixture allocation")
        .id();
    let chosen = Allocation::new(
        AllocationId::new(),
        fixture.node,
        "10.0.0.5".parse().expect("ip"),
        65510,
    );
    fixture
        .harness
        .servers
        .create_allocation(&chosen)
        .await
        .expect("stored");
    let request = |name: &str, allocation: AllocationId| {
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"name":"{name}","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22","node_id":"{}","allocation_id":"{allocation}"}}"#,
                fixture.node
            )))
            .expect("a valid request")
    };

    let created = send(&app, request("chosen", chosen.id())).await;
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(created.into_body(), 64 * 1024)
        .await
        .expect("body");
    let server: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let id: ServerId = server["id"].as_str().expect("id").parse().expect("uuid");
    let bound = fixture
        .harness
        .servers
        .find_allocation(chosen.id())
        .await
        .expect("reads")
        .expect("exists");
    assert_eq!(bound.server_id(), Some(id));
    let lowest = fixture
        .harness
        .servers
        .find_allocation(lowest)
        .await
        .expect("reads")
        .expect("exists");
    assert!(
        lowest.is_free(),
        "the chosen allocation wins over the lowest port"
    );

    let before = fixture.harness.servers.list().await.expect("lists").len();
    let bound_refusal = send(&app, request("again", chosen.id())).await;
    assert_eq!(bound_refusal.status(), StatusCode::CONFLICT);
    assert_eq!(
        fixture.harness.servers.list().await.expect("lists").len(),
        before
    );

    let foreign = Allocation::new(
        AllocationId::new(),
        NodeId::new(),
        "10.0.0.9".parse().expect("ip"),
        65511,
    );
    fixture
        .harness
        .servers
        .create_allocation(&foreign)
        .await
        .expect("stored");
    let foreign_refusal = send(&app, request("foreign", foreign.id())).await;
    assert_eq!(foreign_refusal.status(), StatusCode::NOT_FOUND);
    let unknown_refusal = send(&app, request("unknown", AllocationId::new())).await;
    assert_eq!(unknown_refusal.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        fixture.harness.servers.list().await.expect("lists").len(),
        before
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "the transfer scenario covers reservation, power blocking, node reports, and cancellation"
)]
#[tokio::test]
async fn single_transfer_reserves_allocations_reports_and_blocks_power() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let target_id = NodeId::new();
    let target = domain_nodes::Node::new(
        target_id,
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("node");
    fixture.harness.nodes.create(&target).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        target_id,
        "10.0.0.6".parse().expect("ip"),
        25565,
    );
    fixture
        .harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");

    let started = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/transfer", fixture.server))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"target_node":"{target_id}","allocations":["{}"]}}"#,
                allocation.id()
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(started.into_body(), 64 * 1024)
        .await
        .expect("body");
    let transfer: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(transfer["status"], "in_progress");
    assert!(
        fixture
            .harness
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Transfer { .. })),
        "the transfer job is queued"
    );
    let bound = fixture
        .harness
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("exists");
    assert_eq!(bound.server_id(), Some(fixture.server));

    let power = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"start"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(power.status(), StatusCode::CONFLICT);

    let old_success = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/servers/{}/transfer/report",
                fixture.server
            ))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"from":"old","success":true}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(old_success.status(), StatusCode::CONFLICT);

    let new_success = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/servers/{}/transfer/report",
                fixture.server
            ))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"from":"new","success":true}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(new_success.status(), StatusCode::OK);
    let moved = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    assert_eq!(moved.node_id(), target_id);
    let primary = fixture
        .harness
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("exists");
    assert!(primary.is_primary());

    let cancel = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/servers/{}/transfer", fixture.server))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(cancel.status(), StatusCode::NOT_ACCEPTABLE);
}

#[tokio::test]
async fn batch_transfers_refuse_conflicts_capacity_and_cancel() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let target_id = NodeId::new();
    let mut target = domain_nodes::Node::new(
        target_id,
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("node");
    target
        .set_capacity_details(8, 4096, 100, 0, 0, 0)
        .expect("capacity");
    fixture.harness.nodes.create(&target).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        target_id,
        "10.0.0.6".parse().expect("ip"),
        25565,
    );
    fixture
        .harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    let start = |body: String| {
        let app = app.clone();
        let cookie = fixture.admin.clone();
        let path = format!("/api/v1/nodes/{}/transfer-batches", fixture.node);
        async move {
            send(
                &app,
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("cookie", cookie)
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .expect("a valid request"),
            )
            .await
        }
    };

    let started = start(format!(
        r#"{{"target_node":"{target_id}","servers":["{}"]}}"#,
        fixture.server
    ))
    .await;
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    let bytes = axum::body::to_bytes(started.into_body(), 64 * 1024)
        .await
        .expect("body");
    let batch: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let batch_id = batch["id"].as_str().expect("id").to_owned();
    assert_eq!(batch["items"][0]["status"], "queued");
    let conflict = start(format!(
        r#"{{"target_node":"{target_id}","servers":["{}"]}}"#,
        fixture.server
    ))
    .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);

    let cancel = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/transfer-batches/{batch_id}"))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(cancel.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(cancel.into_body(), 64 * 1024)
        .await
        .expect("body");
    let cancelled: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(cancelled["status"], "cancelled");

    let mut tiny = fixture
        .harness
        .nodes
        .find_by_id(target_id)
        .await
        .expect("reads")
        .expect("exists");
    tiny.set_capacity_details(1, 256, 1, 0, 0, 0).expect("tiny");
    fixture.harness.nodes.update(&tiny).await.expect("updated");
    let no_capacity = start(format!(
        r#"{{"target_node":"{target_id}","servers":["{}"]}}"#,
        fixture.server
    ))
    .await;
    assert_eq!(no_capacity.status(), StatusCode::NOT_ACCEPTABLE);
}

async fn schedule_call(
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

async fn schedule_json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("a JSON document")
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the schedule scenario covers creation, validation, update, timezone, deletion, and activity"
)]
async fn schedules_crud_validate_cron_and_compute_next_run() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);

    let created = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "daily",
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "timezone": "UTC",
            "active": true,
            "online_only": false
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = schedule_json(created).await;
    assert_eq!(created["name"], "daily");
    assert_eq!(created["next_run_at"], "2026-12-16T04:00:00Z");
    assert_eq!(created["active"], true);
    assert_eq!(created["online_only"], false);
    assert_eq!(created["tasks"].as_array().map(Vec::len), Some(0));
    let schedule_id = created["id"].as_str().expect("the schedule id").to_owned();

    let listed = schedule_call(
        &app,
        "GET",
        &fixture.owner,
        &format!("{base}?name=daily&per_page=1&sort=name&direction=desc"),
        None,
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = schedule_json(listed).await;
    assert_eq!(listed["data"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed["meta"]["per_page"], 1);
    assert_eq!(listed["meta"]["total"], 1);

    let invalid = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "broken",
            "minute": "61",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "timezone": "UTC"
        })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let listed = schedule_call(&app, "GET", &fixture.owner, &base, None).await;
    assert_eq!(
        schedule_json(listed).await["data"].as_array().map(Vec::len),
        Some(1),
        "an invalid schedule is not saved"
    );

    let one = format!("{base}/{schedule_id}");
    let updated = schedule_call(
        &app,
        "PATCH",
        &fixture.owner,
        &one,
        Some(serde_json::json!({ "hour": "6" })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = schedule_json(updated).await;
    assert_eq!(updated["hour"], "6");
    assert_eq!(updated["next_run_at"], "2026-12-16T06:00:00Z");

    let zoned = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "new-york",
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "timezone": "America/New_York"
        })),
    )
    .await;
    assert_eq!(zoned.status(), StatusCode::CREATED);
    assert_eq!(
        schedule_json(zoned).await["next_run_at"],
        "2026-12-16T09:00:00Z"
    );

    let fetched = schedule_call(&app, "GET", &fixture.owner, &one, None).await;
    assert_eq!(fetched.status(), StatusCode::OK);
    assert_eq!(schedule_json(fetched).await["name"], "daily");

    let removed = schedule_call(&app, "DELETE", &fixture.owner, &one, None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let missing = schedule_call(&app, "GET", &fixture.owner, &one, None).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    for event in [
        domain_audit::AuditEvent::ServerScheduleCreate,
        domain_audit::AuditEvent::ServerScheduleUpdate,
        domain_audit::AuditEvent::ServerScheduleDelete,
    ] {
        assert!(
            records.iter().any(|record| record.event() == event),
            "a {event:?} activity record exists"
        );
    }
}

#[tokio::test]
async fn manual_schedule_run_is_accepted_and_logged() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);
    let created = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "nightly",
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "active": false
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = schedule_json(created).await;
    let schedule_id: leaf_kernel::id::ScheduleId = created["id"]
        .as_str()
        .expect("the schedule id")
        .parse()
        .expect("a valid schedule id");

    let response = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &format!("{base}/{schedule_id}/execute"),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(
        fixture.harness.jobs.enqueued().iter().any(|job| matches!(
            job,
            domain_servers::job::Job::RunSchedule { schedule_id: id } if *id == schedule_id
        )),
        "the manual run enqueues the worker job"
    );
    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    assert!(
        records
            .iter()
            .any(|record| record.event() == domain_audit::AuditEvent::ServerScheduleExecute),
        "a schedule execute activity record exists"
    );

    let stranger = schedule_call(
        &app,
        "POST",
        &fixture.stranger,
        &format!("{base}/{schedule_id}/execute"),
        None,
    )
    .await;
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_a_schedule_cascades_its_tasks() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);

    let created = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "daily",
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = schedule_json(created).await;
    let schedule_id: leaf_kernel::id::ScheduleId = created["id"]
        .as_str()
        .expect("the schedule id")
        .parse()
        .expect("a valid schedule id");

    let task = ScheduleTask::new(
        ScheduleTaskId::new(),
        NewScheduleTask {
            schedule_id,
            action: "power".to_owned(),
            payload: "restart".to_owned(),
            sequence: 1,
            offset_seconds: 60,
            queued: false,
            continue_on_failure: false,
        },
    )
    .expect("a valid task");
    fixture
        .harness
        .state
        .schedules
        .schedules()
        .create_task(&task)
        .await
        .expect("the task is stored");

    let one = format!("{base}/{schedule_id}");
    let removed = schedule_call(&app, "DELETE", &fixture.owner, &one, None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(
        fixture
            .harness
            .state
            .schedules
            .schedules()
            .list_tasks(schedule_id)
            .await
            .expect("listing tasks succeeds")
            .is_empty(),
        "deleting a schedule removes its tasks"
    );
    let missing = schedule_call(&app, "GET", &fixture.owner, &one, None).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn schedule_endpoints_enforce_server_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);
    let body = serde_json::json!({
        "name": "daily",
        "minute": "0",
        "hour": "4",
        "day_of_month": "*",
        "month": "*",
        "day_of_week": "*"
    });

    let stranger_list = schedule_call(&app, "GET", &fixture.stranger, &base, None).await;
    assert_eq!(stranger_list.status(), StatusCode::NOT_FOUND);
    let stranger_create =
        schedule_call(&app, "POST", &fixture.stranger, &base, Some(body.clone())).await;
    assert_eq!(stranger_create.status(), StatusCode::NOT_FOUND);

    let reader = subuser_cookie(&fixture, "schedule-reader@example.com", &["schedule.read"]).await;
    let reader_list = schedule_call(&app, "GET", &reader, &base, None).await;
    assert_eq!(reader_list.status(), StatusCode::OK);
    let reader_create = schedule_call(&app, "POST", &reader, &base, Some(body.clone())).await;
    assert_eq!(reader_create.status(), StatusCode::FORBIDDEN);

    let creator = subuser_cookie(
        &fixture,
        "schedule-creator@example.com",
        &["schedule.create"],
    )
    .await;
    let created = schedule_call(&app, "POST", &creator, &base, Some(body)).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = schedule_json(created).await;
    let one = format!(
        "{base}/{}",
        created["id"].as_str().expect("the schedule id")
    );
    let creator_update = schedule_call(
        &app,
        "PATCH",
        &creator,
        &one,
        Some(serde_json::json!({ "hour": "5" })),
    )
    .await;
    assert_eq!(creator_update.status(), StatusCode::FORBIDDEN);

    let manager = subuser_cookie(
        &fixture,
        "schedule-manager@example.com",
        &["schedule.update", "schedule.delete"],
    )
    .await;
    let updated = schedule_call(
        &app,
        "PATCH",
        &manager,
        &one,
        Some(serde_json::json!({ "hour": "5" })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let removed = schedule_call(&app, "DELETE", &manager, &one, None).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn schedule_creation_is_rate_limited_per_server() {
    let fixture = fixture().await;
    set_rate_limit(
        &fixture.harness,
        domain_settings::RateLimitActionSetting::ScheduleCreate,
        1,
    )
    .await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);
    let body = |name: &str| {
        serde_json::json!({
            "name": name,
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "timezone": "UTC",
            "active": true,
            "online_only": false
        })
    };
    let refused = subuser_cookie(&fixture, "no-schedule@example.com", &["file.read"]).await;
    let denied = schedule_call(&app, "POST", &refused, &base, Some(body("denied"))).await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let throttled = schedule_call(&app, "POST", &refused, &base, Some(body("again"))).await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = schedule_json(throttled).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    let created = schedule_call(&app, "POST", &fixture.owner, &base, Some(body("daily"))).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let limited = schedule_call(&app, "POST", &fixture.owner, &base, Some(body("hourly"))).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
}
async fn response_json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).expect("json")
}

#[tokio::test]
async fn binary_prefix_reports_2048_mb_as_2_gib() {
    let fixture = fixture().await;
    fixture.harness.gateway.set_memory_limit_mb(2048);
    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            display_units: Some(domain_settings::DisplayUnits::Binary),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    let app = app(&fixture.harness);
    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/resources", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let stats = response_json(response).await;
    assert_eq!(stats["memory_limit_mb"], 2048);
    assert_eq!(stats["memory_limit_display"], "2 GiB");
}

#[tokio::test]
async fn client_allocations_use_the_configured_port_range_and_create_one() {
    use domain_servers::{Allocation, FeatureLimits};
    use leaf_kernel::id::AllocationId as Id;

    let fixture = fixture().await;
    let mut server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    server.set_feature_limits(FeatureLimits::new(0, 2, 0));
    fixture
        .harness
        .servers
        .update(&server)
        .await
        .expect("updated");
    let outside = Allocation::new(
        Id::new(),
        fixture.node,
        "10.0.0.5".parse().expect("ip"),
        30000,
    );
    fixture
        .harness
        .servers
        .create_allocation(&outside)
        .await
        .expect("stored");
    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            client_allocations_enabled: Some(true),
            allocation_creation_enabled: Some(true),
            allocation_port_range: Some(
                domain_settings::PortRange::new(25565, 25570).expect("range"),
            ),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    let app = app(&fixture.harness);
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::CREATED,
        "{:?}",
        response.status()
    );
    let allocation = response_json(response).await;
    let port = allocation["port"].as_u64().expect("port");
    assert!(
        (25565..=25570).contains(&port),
        "the allocation port {port} is inside the configured range"
    );
}

#[tokio::test]
async fn transfer_batch_timeout_marks_waiting_items_failed() {
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let target_id = NodeId::new();
    let mut target = domain_nodes::Node::new(
        target_id,
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("node");
    target
        .set_capacity_details(8, 4096, 100, 0, 0, 0)
        .expect("capacity");
    fixture.harness.nodes.create(&target).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        target_id,
        "10.0.0.6".parse().expect("ip"),
        25565,
    );
    fixture
        .harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    let started = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/nodes/{}/transfer-batches", fixture.node))
            .header("cookie", &fixture.admin)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"target_node":"{target_id}","servers":["{}"]}}"#,
                fixture.server
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    fixture
        .harness
        .state
        .transfers
        .drive_batches(0)
        .await
        .expect("starts the item");

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            transfer_batch_timeout_minutes: Some(60),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    fixture.harness.fixed_clock.advance(61 * 60);

    let listed = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/v1/nodes/{}/transfer-batches?status=completed&per_page=1&sort=status",
                fixture.node
            ))
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let batches = response_json(listed).await;
    assert_eq!(batches["data"][0]["status"], "completed");
    assert_eq!(batches["data"][0]["items"][0]["status"], "failed");
    assert!(
        batches["data"][0]["items"][0]["error"]
            .as_str()
            .expect("error")
            .contains("timed out")
    );
    assert_eq!(batches["meta"]["total"], 1);
}

#[tokio::test]
async fn demo_mode_restricts_accounts_to_read_only_server_permissions() {
    let fixture = fixture().await;
    let mut environment = app_settings::SettingsEnvironment::default();
    environment.set_demo_mode(true);
    fixture.harness.state.settings.set_environment(environment);
    let app = app(&fixture.harness);

    let read = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);

    let rename = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"hijacked"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rename.status(), StatusCode::FORBIDDEN);

    let power = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"start"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(power.status(), StatusCode::FORBIDDEN);
}
async fn create_schedule(app: &Router, cookie: &str, server: ServerId, name: &str) -> String {
    let base = format!("/api/v1/servers/{server}/schedules");
    let response = schedule_call(
        app,
        "POST",
        cookie,
        &base,
        Some(serde_json::json!({
            "name": name,
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*"
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    schedule_json(response).await["id"]
        .as_str()
        .expect("the schedule id")
        .to_owned()
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the task scenario covers creation, offset bounds, reordering, deletion, limits, and activity"
)]
async fn schedule_tasks_crud_reorder_and_validate() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let schedule_id = create_schedule(&app, &fixture.owner, fixture.server, "daily").await;
    let tasks = format!(
        "/api/v1/servers/{}/schedules/{schedule_id}/tasks",
        fixture.server
    );
    let one = format!("/api/v1/servers/{}/schedules/{schedule_id}", fixture.server);

    let created = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "power",
            "payload": "restart",
            "offset": 60
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let first = schedule_json(created).await;
    assert_eq!(first["action"], "power");
    assert_eq!(first["payload"], "restart");
    assert_eq!(first["sequence"], 1);
    assert_eq!(first["offset"], 60);
    let first_id = first["id"].as_str().expect("the task id").to_owned();

    let out_of_range = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "power",
            "payload": "start",
            "offset": 901
        })),
    )
    .await;
    assert_eq!(out_of_range.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "explode",
            "payload": "x",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let backup_at_zero = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "backup",
            "payload": "",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(backup_at_zero.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("the server exists");
    server.set_feature_limits(domain_servers::FeatureLimits::new(0, 0, 1));
    fixture
        .harness
        .servers
        .update(&server)
        .await
        .expect("updates");

    let backup = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "backup",
            "payload": "",
            "offset": 30
        })),
    )
    .await;
    assert_eq!(backup.status(), StatusCode::CREATED);
    let backup = schedule_json(backup).await;
    assert_eq!(backup["sequence"], 2);
    let backup_id = backup["id"]
        .as_str()
        .expect("the backup task id")
        .to_owned();

    let command = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "command",
            "payload": "say hi",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(command.status(), StatusCode::CREATED);
    let command = schedule_json(command).await;
    assert_eq!(command["sequence"], 3);
    let command_id = command["id"]
        .as_str()
        .expect("the command task id")
        .to_owned();

    let removed = schedule_call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("{tasks}/{backup_id}"),
        None,
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let fetched = schedule_call(&app, "GET", &fixture.owner, &one, None).await;
    assert_eq!(fetched.status(), StatusCode::OK);
    let schedule = schedule_json(fetched).await;
    let listed = schedule["tasks"].as_array().expect("tasks");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["id"], first_id);
    assert_eq!(listed[0]["sequence"], 1);
    assert_eq!(listed[1]["id"], command_id);
    assert_eq!(listed[1]["sequence"], 2);

    let updated = schedule_call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("{tasks}/{command_id}"),
        Some(serde_json::json!({
            "sequence": 1,
            "payload": "say bye",
            "offset": 900,
            "queued": true,
            "continue_on_failure": true
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = schedule_json(updated).await;
    assert_eq!(updated["sequence"], 1);
    assert_eq!(updated["payload"], "say bye");
    assert_eq!(updated["offset"], 900);
    assert_eq!(updated["queued"], true);
    assert_eq!(updated["continue_on_failure"], true);

    let fetched = schedule_call(&app, "GET", &fixture.owner, &one, None).await;
    let schedule = schedule_json(fetched).await;
    let listed = schedule["tasks"].as_array().expect("tasks");
    assert_eq!(listed[0]["id"], command_id);
    assert_eq!(listed[0]["sequence"], 1);
    assert_eq!(listed[1]["id"], first_id);
    assert_eq!(listed[1]["sequence"], 2);

    for _ in 0..8 {
        let added = schedule_call(
            &app,
            "POST",
            &fixture.owner,
            &tasks,
            Some(serde_json::json!({
                "action": "power",
                "payload": "start",
                "offset": 0
            })),
        )
        .await;
        assert_eq!(added.status(), StatusCode::CREATED);
    }
    let over_limit = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &tasks,
        Some(serde_json::json!({
            "action": "power",
            "payload": "start",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(over_limit.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(fixture.server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity lists");
    let records = page.entries();
    for event in [
        domain_audit::AuditEvent::ServerTaskCreate,
        domain_audit::AuditEvent::ServerTaskUpdate,
        domain_audit::AuditEvent::ServerTaskDelete,
    ] {
        assert!(
            records.iter().any(|record| record.event() == event),
            "a {event:?} activity record exists"
        );
    }
}

#[tokio::test]
async fn schedule_task_action_permissions_and_scoping_are_enforced() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let schedule_id = create_schedule(&app, &fixture.owner, fixture.server, "daily").await;
    let tasks = format!(
        "/api/v1/servers/{}/schedules/{schedule_id}/tasks",
        fixture.server
    );

    let stranger = schedule_call(
        &app,
        "POST",
        &fixture.stranger,
        &tasks,
        Some(serde_json::json!({
            "action": "power",
            "payload": "start",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);

    let reader = subuser_cookie(&fixture, "task-reader@example.com", &["schedule.read"]).await;
    let reader_create = schedule_call(
        &app,
        "POST",
        &reader,
        &tasks,
        Some(serde_json::json!({
            "action": "power",
            "payload": "start",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(reader_create.status(), StatusCode::FORBIDDEN);

    let updater = subuser_cookie(&fixture, "task-updater@example.com", &["schedule.update"]).await;
    let denied = schedule_call(
        &app,
        "POST",
        &updater,
        &tasks,
        Some(serde_json::json!({
            "action": "command",
            "payload": "say hi",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);

    let operator = subuser_cookie(
        &fixture,
        "task-operator@example.com",
        &["schedule.update", "control.console"],
    )
    .await;
    let allowed = schedule_call(
        &app,
        "POST",
        &operator,
        &tasks,
        Some(serde_json::json!({
            "action": "command",
            "payload": "say hi",
            "offset": 0
        })),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::CREATED);
    let allowed = schedule_json(allowed).await;
    let task_id = allowed["id"].as_str().expect("the task id").to_owned();

    let denied_update = schedule_call(
        &app,
        "PATCH",
        &updater,
        &format!("{tasks}/{task_id}"),
        Some(serde_json::json!({ "payload": "say bye" })),
    )
    .await;
    assert_eq!(denied_update.status(), StatusCode::FORBIDDEN);

    let deleted = schedule_call(
        &app,
        "DELETE",
        &updater,
        &format!("{tasks}/{task_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}
#[expect(
    clippy::too_many_lines,
    reason = "the round-trip scenario covers export, import, re-export, listing, and task fields"
)]
#[tokio::test]
async fn schedules_export_and_import_round_trip() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);

    let created = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &base,
        Some(serde_json::json!({
            "name": "daily",
            "minute": "0",
            "hour": "4",
            "day_of_month": "*",
            "month": "*",
            "day_of_week": "*",
            "timezone": "UTC"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = schedule_json(created).await;
    let schedule_id: leaf_kernel::id::ScheduleId = created["id"]
        .as_str()
        .expect("the schedule id")
        .parse()
        .expect("a valid schedule id");
    for task in [
        ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id,
                action: "power".to_owned(),
                payload: "restart".to_owned(),
                sequence: 1,
                offset_seconds: 60,
                queued: false,
                continue_on_failure: false,
            },
        )
        .expect("a valid task"),
        ScheduleTask::new(
            ScheduleTaskId::new(),
            NewScheduleTask {
                schedule_id,
                action: "command".to_owned(),
                payload: "say hello".to_owned(),
                sequence: 2,
                offset_seconds: 120,
                queued: true,
                continue_on_failure: true,
            },
        )
        .expect("a valid task"),
    ] {
        fixture
            .harness
            .state
            .schedules
            .schedules()
            .create_task(&task)
            .await
            .expect("the task is stored");
    }

    let exported = schedule_call(
        &app,
        "GET",
        &fixture.owner,
        &format!("{base}/{schedule_id}/export"),
        None,
    )
    .await;
    assert_eq!(exported.status(), StatusCode::OK);
    let exported = schedule_json(exported).await;
    assert_eq!(exported["version"], 1);
    assert_eq!(exported["name"], "daily");
    assert_eq!(exported["minute"], "0");
    assert_eq!(exported["hour"], "4");
    assert_eq!(exported["day_of_month"], "*");
    assert_eq!(exported["month"], "*");
    assert_eq!(exported["day_of_week"], "*");
    assert_eq!(exported["timezone"], "UTC");
    assert_eq!(exported["active"], true);
    assert_eq!(exported["online_only"], false);
    let exported_tasks = exported["tasks"].as_array().expect("tasks");
    assert_eq!(exported_tasks.len(), 2);
    assert_eq!(exported_tasks[0]["action"], "power");
    assert_eq!(exported_tasks[0]["payload"], "restart");
    assert_eq!(exported_tasks[0]["offset"], 60);
    assert_eq!(exported_tasks[0]["queued"], false);
    assert_eq!(exported_tasks[0]["continue_on_failure"], false);
    assert_eq!(exported_tasks[1]["action"], "command");
    assert_eq!(exported_tasks[1]["payload"], "say hello");
    assert_eq!(exported_tasks[1]["offset"], 120);
    assert_eq!(exported_tasks[1]["queued"], true);
    assert_eq!(exported_tasks[1]["continue_on_failure"], true);

    let imported = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &format!("{base}/import"),
        Some(serde_json::json!({ "document": exported })),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let imported = schedule_json(imported).await;
    assert_ne!(imported["id"], created["id"]);
    assert_eq!(imported["name"], "daily");
    assert_eq!(imported["minute"], "0");
    assert_eq!(imported["hour"], "4");
    assert_eq!(imported["day_of_month"], "*");
    assert_eq!(imported["month"], "*");
    assert_eq!(imported["day_of_week"], "*");
    assert_eq!(imported["timezone"], "UTC");
    assert_eq!(imported["active"], true);
    assert_eq!(imported["online_only"], false);
    assert_eq!(imported["next_run_at"], created["next_run_at"]);
    let imported_tasks = imported["tasks"].as_array().expect("tasks");
    assert_eq!(imported_tasks.len(), 2);
    for (imported_task, exported_task) in imported_tasks.iter().zip(exported_tasks) {
        for field in [
            "action",
            "payload",
            "offset",
            "queued",
            "continue_on_failure",
        ] {
            assert_eq!(
                imported_task[field], exported_task[field],
                "task field {field}"
            );
        }
    }
    assert_eq!(imported_tasks[0]["sequence"], 1);
    assert_eq!(imported_tasks[1]["sequence"], 2);

    let listed = schedule_call(&app, "GET", &fixture.owner, &base, None).await;
    assert_eq!(
        schedule_json(listed).await["data"].as_array().map(Vec::len),
        Some(2)
    );

    let imported_id = imported["id"].as_str().expect("the imported id");
    let reexported = schedule_call(
        &app,
        "GET",
        &fixture.owner,
        &format!("{base}/{imported_id}/export"),
        None,
    )
    .await;
    assert_eq!(reexported.status(), StatusCode::OK);
    assert_eq!(schedule_json(reexported).await, exported);
}

#[tokio::test]
async fn schedule_import_rejects_invalid_documents() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);
    let import_path = format!("{base}/import");
    let mut document = serde_json::json!({
        "version": 1,
        "name": "broken",
        "minute": "0",
        "hour": "4",
        "day_of_month": "*",
        "month": "*",
        "day_of_week": "*",
        "timezone": "UTC",
        "active": true,
        "online_only": false,
        "tasks": [{
            "action": "explode",
            "payload": "",
            "offset": 0,
            "queued": false,
            "continue_on_failure": false
        }]
    });

    let rejected = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({ "document": document })),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem = schedule_json(rejected).await;
    assert_eq!(problem["status"], 422);
    let errors = problem["errors"]["tasks"].as_array().expect("task errors");
    assert!(
        errors.iter().any(|message| {
            message
                .as_str()
                .is_some_and(|text| text.contains("unknown task action `explode`"))
        }),
        "unexpected problem: {problem}"
    );

    document["tasks"][0]["action"] = serde_json::json!("power");
    document["tasks"][0]["payload"] = serde_json::json!("explode");
    let rejected = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({ "document": document })),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let malformed = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({
            "document": { "version": 1, "name": "broken" }
        })),
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut invalid_cron = document.clone();
    invalid_cron["tasks"] = serde_json::json!([]);
    invalid_cron["minute"] = serde_json::json!("61");
    let rejected = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({ "document": invalid_cron })),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem = schedule_json(rejected).await;
    assert!(problem["errors"]["minute"].is_array());

    let empty = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let listed = schedule_call(&app, "GET", &fixture.owner, &base, None).await;
    assert_eq!(
        schedule_json(listed).await["data"].as_array().map(Vec::len),
        Some(0),
        "no invalid document creates a schedule"
    );
}

#[tokio::test]
async fn schedule_import_reads_a_document_from_a_url() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let base = format!("/api/v1/servers/{}/schedules", fixture.server);
    let import_path = format!("{base}/import");
    let document = serde_json::json!({
        "version": 1,
        "name": "from-url",
        "minute": "0",
        "hour": "4",
        "day_of_month": "*",
        "month": "*",
        "day_of_week": "*",
        "timezone": "UTC",
        "active": true,
        "online_only": false,
        "tasks": [{
            "action": "power",
            "payload": "restart",
            "offset": 60,
            "queued": false,
            "continue_on_failure": false
        }]
    });
    let payload = document.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let server = tokio::spawn(async move {
        let route = axum::routing::get(move || {
            let document = payload.clone();
            async move { axum::Json(document) }
        });
        let _ = axum::serve(listener, Router::new().route("/schedule.json", route)).await;
    });

    let imported = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({
            "url": format!("http://{address}/schedule.json")
        })),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let imported = schedule_json(imported).await;
    assert_eq!(imported["name"], "from-url");
    assert_eq!(imported["tasks"].as_array().map(Vec::len), Some(1));
    assert_eq!(imported["tasks"][0]["action"], "power");
    assert_eq!(imported["tasks"][0]["payload"], "restart");

    let invalid = schedule_call(
        &app,
        "POST",
        &fixture.owner,
        &import_path,
        Some(serde_json::json!({ "url": "ftp://example.test/schedule.json" })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    server.abort();
}

#[test]
fn openapi_document_lists_schedule_import_and_export() {
    let document = http_servers::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");
    assert!(paths.contains_key("/api/v1/servers/{id}/schedules/import"));
    assert!(paths.contains_key("/api/v1/servers/{id}/schedules/{schedule}/export"));
}

#[test]
fn openapi_document_lists_reinstall() {
    let document = http_servers::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");
    assert!(paths.contains_key("/api/v1/servers/{id}/reinstall"));
}

#[tokio::test]
async fn task_types_list_builtins_and_extension_actions() {
    let fixture = fixture().await;
    fixture
        .harness
        .state
        .extensions
        .register(
            "audit",
            domain_extensions::ResolvedExtensionPoints {
                task_types: vec![domain_extensions::TaskTypeDefinition {
                    action: "audit_flush".into(),
                    permission: domain_access::ServerPermission::StartupUpdate,
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");
    let app = app(&fixture.harness);

    let response = schedule_call(&app, "GET", &fixture.owner, "/api/v1/task-types", None).await;

    assert_eq!(response.status(), StatusCode::OK);
    let tasks = schedule_json(response).await;
    let tasks = tasks["data"].as_array().expect("task types");
    for action in ["power", "command", "delete_files", "backup", "audit_flush"] {
        assert!(
            tasks.iter().any(|task| task["action"] == action),
            "missing task type {action}"
        );
    }
    let audit = tasks
        .iter()
        .find(|task| task["action"] == "audit_flush")
        .expect("extension action listed");
    assert_eq!(audit["extension"], "audit");

    let filtered = schedule_call(
        &app,
        "GET",
        &fixture.owner,
        "/api/v1/task-types?extension=audit&per_page=1&sort=action&direction=desc",
        None,
    )
    .await;
    let filtered = schedule_json(filtered).await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["action"], "audit_flush");
    assert_eq!(filtered["meta"]["total"], 1);
    assert_eq!(audit["permissions"], serde_json::json!(["startup.update"]));

    let anonymous = send(
        &app,
        Request::builder()
            .uri("/api/v1/task-types")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_power_action_with_an_api_key_records_the_access_token() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let (key_id, secret) = fixture.harness.issue_api_key(fixture.owner_id, &[]).await;

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"stop"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let recorded = fixture
        .harness
        .activity_access_token("server.power_requested")
        .await;
    assert_eq!(recorded, Some(key_id));
}

#[tokio::test]
async fn settings_changes_are_refused_with_409_in_every_conflict_state() {
    let states = [
        "suspended",
        "installing",
        "uninstalled",
        "restoring",
        "migrating",
        "maintenance",
    ];
    for state in states {
        let fixture = fixture().await;
        if state == "maintenance" {
            let mut node = fixture
                .harness
                .nodes
                .find_by_id(fixture.node)
                .await
                .expect("reads")
                .expect("exists");
            node.set_status(domain_nodes::NodeStatus::Maintenance);
            fixture.harness.nodes.update(&node).await.expect("updated");
        } else {
            let mut server = fixture
                .harness
                .servers
                .find_by_id(fixture.server)
                .await
                .expect("reads")
                .expect("exists");
            match state {
                "suspended" => server.suspend().expect("suspended"),
                "installing" => server.start_install().expect("installing"),
                "uninstalled" => server.set_installed(false, jiff::Timestamp::now()),
                "restoring" => server.begin_restore().expect("restoring"),
                "migrating" => server.begin_migrate(NodeId::new()).expect("migrating"),
                other => panic!("unknown state {other}"),
            }
            fixture
                .harness
                .servers
                .update(&server)
                .await
                .expect("updated");
        }

        let app = app(&fixture.harness);
        let path = format!("/api/v1/servers/{}", fixture.server);
        let rename = lifecycle_call(
            &app,
            "PATCH",
            &fixture.owner,
            &path,
            Some(serde_json::json!({ "name": "renamed" })),
        )
        .await;
        assert_eq!(rename.status(), StatusCode::CONFLICT, "{state}: rename");

        let description = lifecycle_call(
            &app,
            "PATCH",
            &fixture.owner,
            &path,
            Some(serde_json::json!({ "description": "changed" })),
        )
        .await;
        assert_eq!(
            description.status(),
            StatusCode::CONFLICT,
            "{state}: description"
        );

        let image = lifecycle_call(
            &app,
            "PATCH",
            &fixture.owner,
            &path,
            Some(serde_json::json!({ "image": "images:alpine/3.22" })),
        )
        .await;
        assert_eq!(image.status(), StatusCode::CONFLICT, "{state}: image");

        let icon = lifecycle_call(
            &app,
            "POST",
            &fixture.owner,
            &format!("{path}/icon"),
            Some(serde_json::json!({ "icon": "data:image/png;base64,AA==" })),
        )
        .await;
        assert_eq!(icon.status(), StatusCode::CONFLICT, "{state}: upload icon");

        let remove_icon = lifecycle_call(
            &app,
            "DELETE",
            &fixture.owner,
            &format!("{path}/icon"),
            None,
        )
        .await;
        assert_eq!(
            remove_icon.status(),
            StatusCode::CONFLICT,
            "{state}: remove icon"
        );
    }
}

#[tokio::test]
async fn paged_server_lists_accept_query_string_page_numbers() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    for (path, cookie) in [
        (
            "/api/v1/admin/servers?page=1&per_page=25",
            fixture.admin.as_str(),
        ),
        ("/api/v1/servers?page=1&per_page=25", fixture.owner.as_str()),
    ] {
        let response = send(
            &app,
            Request::builder()
                .uri(path)
                .header("cookie", cookie)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("a readable body");
        let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
        assert_eq!(page["meta"]["page"], 1, "{page}");
        assert_eq!(page["meta"]["per_page"], 25, "{page}");
    }
}

#[tokio::test]
async fn structured_filters_narrow_servers_and_reject_unknown_fields() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let matching = format!(
        "/api/v1/admin/servers?filter=%7B%22combinator%22%3A%22and%22%2C%22rules%22%3A%5B%7B%22field%22%3A%22owner_id%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22{}%22%7D%5D%7D",
        fixture.owner_id
    );
    let response = send(
        &app,
        Request::builder()
            .uri(matching)
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["name"], "mine");

    let by_node = format!(
        "/api/v1/admin/servers?filter=%7B%22combinator%22%3A%22and%22%2C%22rules%22%3A%5B%7B%22field%22%3A%22node_id%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22{}%22%7D%5D%7D",
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .uri(by_node)
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    assert_eq!(page["data"].as_array().expect("a list").len(), 1, "{page}");

    let other_node = format!(
        "/api/v1/admin/servers?filter=%7B%22combinator%22%3A%22and%22%2C%22rules%22%3A%5B%7B%22field%22%3A%22node_id%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22{}%22%7D%5D%7D",
        NodeId::new()
    );
    let response = send(
        &app,
        Request::builder()
            .uri(other_node)
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    assert_eq!(page["data"].as_array().expect("a list").len(), 0, "{page}");

    let unknown = "/api/v1/admin/servers?filter=%7B%22combinator%22%3A%22and%22%2C%22rules%22%3A%5B%7B%22field%22%3A%22password%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22secret%22%7D%5D%7D";
    let response = send(
        &app,
        Request::builder()
            .uri(unknown)
            .header("cookie", &fixture.admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn allocation_changes_reapply_the_firewall_with_public_ports() {
    use domain_firewall::{FirewallRule, PortRange, Protocol, RuleAction};
    use domain_servers::Allocation;
    use leaf_kernel::id::AllocationId as Id;

    let mut fixture = fixture().await;
    fixture.harness.state.features = http_core::ClientFeatures::new(true, true);
    let mut server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    server.set_feature_limits(domain_servers::FeatureLimits::new(0, 2, 0));
    fixture
        .harness
        .servers
        .update(&server)
        .await
        .expect("updated");
    fixture
        .harness
        .state
        .firewall
        .set_server_rules(
            fixture.server,
            vec![
                FirewallRule::new(
                    RuleAction::Allow,
                    Protocol::Tcp,
                    "0.0.0.0/0".to_owned(),
                    "0.0.0.0/0".to_owned(),
                    PortRange::single(25565).expect("a port"),
                )
                .expect("a valid rule"),
            ],
        )
        .await
        .expect("rules applied");
    for port in [25565, 25566] {
        let allocation = Allocation::new(
            Id::new(),
            fixture.node,
            "10.0.0.5".parse().expect("ip"),
            port,
        );
        fixture
            .harness
            .servers
            .create_allocation(&allocation)
            .await
            .expect("stored");
    }
    let app = app(&fixture.harness);
    let mut ids = Vec::new();
    for _ in 0..2 {
        let response = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{}/allocations", fixture.server))
                .header("cookie", &fixture.owner)
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let view = response_json(response).await;
        ids.push(view["id"].as_str().expect("an id").to_owned());
    }
    let calls = fixture.harness.gateway.firewall_calls();
    assert_eq!(
        calls.len(),
        3,
        "one apply plus one reapply per added allocation"
    );
    assert_eq!(public_ports(&calls[2].1.public_ports), vec![25565, 25566]);

    let released = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!(
                "/api/v1/servers/{}/allocations/{}",
                fixture.server, ids[0]
            ))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(released.status(), StatusCode::NO_CONTENT);
    let calls = fixture.harness.gateway.firewall_calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(public_ports(&calls[3].1.public_ports), vec![25566]);
}

fn public_ports(ports: &[domain_nodes::PublicPort]) -> Vec<u16> {
    ports.iter().map(|port| port.port).collect()
}

#[tokio::test]
async fn console_handoff_answers_the_node_url_and_ticket_without_relaying() {
    let fixture = fixture().await;
    let node_url = "https://node.example.com:7172/v1/console/fake-container?ticket=ticket-1";
    fixture
        .harness
        .gateway
        .set_console_ticket(Some(domain_nodes::DataPortTicket {
            url: node_url.to_owned(),
            ticket: "ticket-1".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await;
    assert_eq!(body["url"], node_url);
    assert_eq!(body["ticket"], "ticket-1");
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls
            .iter()
            .any(|call| call == "console_ticket:fake-container:false"),
        "{calls:?}"
    );
    assert!(
        calls.iter().all(|call| call != "console:fake-container"),
        "no console payload or relay call crosses the panel: {calls:?}"
    );
}

#[tokio::test]
async fn vnc_handoff_answers_the_node_url_and_ticket_without_relaying() {
    let fixture = fixture().await;
    let mut vm = Server::new(
        ServerId::new(),
        ServerOwner::User(fixture.owner_id),
        fixture.node,
        "vm".to_owned(),
        ServerKind::Vm,
        spec(),
    )
    .expect("a valid server");
    vm.set_provider_id(Some("vm-1".to_owned()));
    vm.mark_running().expect("running");
    fixture.harness.servers.create(&vm).await.expect("stored");
    let node_url = "https://node.example.com:7172/v1/vnc/vm-1?ticket=ticket-vnc";
    fixture
        .harness
        .gateway
        .set_console_ticket(Some(domain_nodes::DataPortTicket {
            url: node_url.to_owned(),
            ticket: "ticket-vnc".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/vnc", vm.id()))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = response_json(response).await;
    assert_eq!(body["url"], node_url);
    assert_eq!(body["ticket"], "ticket-vnc");
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls.iter().any(|call| call == "console_ticket:vm-1:true"),
        "{calls:?}"
    );
}

async fn set_relay_policy(harness: &Harness, node: NodeId, policy: domain_nodes::RelayPolicy) {
    let mut record = harness
        .nodes
        .find_by_id(node)
        .await
        .expect("reads")
        .expect("node exists");
    let mut endpoint = record.data_endpoint().clone();
    endpoint.relay_policy = policy;
    record.set_data_endpoint(endpoint).expect("valid endpoint");
    harness.nodes.update(&record).await.expect("updated");
}

#[tokio::test]
async fn console_falls_back_to_the_panel_relay_after_a_direct_failure() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    socket
        .send(Message::Text("fallback".into()))
        .await
        .expect("the frame is sent");
    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(frame, Message::Binary(b"fallback".to_vec().into()));
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls.iter().any(|call| call == "console:fake-container"),
        "the panel relayed the console: {calls:?}"
    );
}

#[tokio::test]
async fn relay_policy_always_skips_the_direct_ticket() {
    let fixture = fixture().await;
    set_relay_policy(
        &fixture.harness,
        fixture.node,
        domain_nodes::RelayPolicy::Always,
    )
    .await;
    fixture
        .harness
        .gateway
        .set_console_ticket(Some(domain_nodes::DataPortTicket {
            url: "https://node.example.com:7172/v1/console/fake-container?ticket=t1".to_owned(),
            ticket: "t1".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    socket
        .send(Message::Text("always".into()))
        .await
        .expect("the frame is sent");
    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(frame, Message::Binary(b"always".to_vec().into()));
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls
            .iter()
            .all(|call| !call.starts_with("console_ticket:")),
        "an always-relay node offers no direct ticket: {calls:?}"
    );
    assert!(calls.iter().any(|call| call == "console:fake-container"));
}

#[tokio::test]
async fn relay_policy_never_refuses_to_relay_a_failed_direct_ticket() {
    let fixture = fixture().await;
    set_relay_policy(
        &fixture.harness,
        fixture.node,
        domain_nodes::RelayPolicy::Never,
    )
    .await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls
            .iter()
            .any(|call| call == "console_ticket:fake-container:false"),
        "the direct ticket was attempted: {calls:?}"
    );
    assert!(
        calls.iter().all(|call| call != "console:fake-container"),
        "a never-relay node does not relay: {calls:?}"
    );
}

#[tokio::test]
async fn a_websocket_upgrade_relays_even_when_a_direct_ticket_is_available() {
    let fixture = fixture().await;
    fixture
        .harness
        .gateway
        .set_console_ticket(Some(domain_nodes::DataPortTicket {
            url: "https://node.example.com:7172/v1/console/fake-container?ticket=ticket-1"
                .to_owned(),
            ticket: "ticket-1".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    socket
        .send(Message::Text("relay".into()))
        .await
        .expect("the frame is sent");
    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(frame, Message::Binary(b"relay".to_vec().into()));
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls.iter().any(|call| call == "console:fake-container"),
        "an upgrading browser is relayed, not handed a ticket: {calls:?}"
    );
}

#[tokio::test]
async fn relay_policy_never_refuses_a_websocket_relay() {
    let fixture = fixture().await;
    set_relay_policy(
        &fixture.harness,
        fixture.node,
        domain_nodes::RelayPolicy::Never,
    )
    .await;
    let address = serve(&fixture.harness).await;

    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
            "ws://{address}/api/v1/servers/{}/console",
            fixture.server
        ))
        .expect("a websocket request");
    request.headers_mut().insert(
        "cookie",
        fixture.owner.parse().expect("a valid cookie header"),
    );
    let response = tokio_tungstenite::connect_async(request)
        .await
        .expect_err("a never node refuses the relay upgrade");
    let status = match response {
        tokio_tungstenite::tungstenite::Error::Http(response) => response.status(),
        other => panic!("expected an http refusal, got {other:?}"),
    };
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_vnc_websocket_upgrade_relays_even_when_a_direct_ticket_is_available() {
    let fixture = fixture().await;
    let mut vm = Server::new(
        ServerId::new(),
        ServerOwner::User(fixture.owner_id),
        fixture.node,
        "vm".to_owned(),
        ServerKind::Vm,
        spec(),
    )
    .expect("a valid server");
    vm.set_provider_id(Some("vm-1".to_owned()));
    vm.mark_running().expect("running");
    fixture.harness.servers.create(&vm).await.expect("stored");
    fixture
        .harness
        .gateway
        .set_console_ticket(Some(domain_nodes::DataPortTicket {
            url: "https://node.example.com:7172/v1/vnc/vm-1?ticket=ticket-vnc".to_owned(),
            ticket: "ticket-vnc".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let address = serve(&fixture.harness).await;

    let socket = connect(
        address,
        &format!("/api/v1/servers/{}/vnc", vm.id()),
        &fixture.owner,
    )
    .await;
    drop(socket);
    let calls = fixture.harness.gateway.calls();
    assert!(
        calls
            .iter()
            .all(|call| !call.starts_with("console_ticket:")),
        "an upgrading browser is relayed, not handed a ticket: {calls:?}"
    );
}
