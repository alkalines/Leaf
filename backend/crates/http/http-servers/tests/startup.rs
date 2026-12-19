//! Router tests for server startup: selection, variable editing, visibility,
//! editability, image restriction, and resolved command substitution.

use app_eggs::{NewEgg, NewEggVariable};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_servers::{Allocation, ServerRepository};
use http_core::testing::Harness;
use leaf_kernel::id::{AllocationId, EggId, NodeId, ServerId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

const STARTUP: &str = "java -Xmx{{SERVER_MEMORY}}M -Dport={{SERVER_PORT}} -Dver={{JAVA_VERSION}} -Drcon={{RCON_PASSWORD}} -Dro={{READ_ONLY}} -Dopt={{OPTIONAL}} -jar server.jar";
const ALT_STARTUP: &str = "java -jar alt.jar";
const PAPER_STARTUP: &str = "java -Xmx{{SERVER_MEMORY}}M -Dport={{SERVER_PORT}} -Dver={{JAVA_VERSION}} -Dextra={{EXTRA}} -Drcon={{RCON_PASSWORD}} -jar paper.jar";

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

fn variable(
    env_variable: &str,
    default_value: &str,
    rules: &[&str],
    sort_order: i32,
    user_viewable: bool,
    user_editable: bool,
) -> NewEggVariable {
    NewEggVariable {
        name: env_variable.to_owned(),
        description: String::new(),
        env_variable: env_variable.to_owned(),
        default_value: default_value.to_owned(),
        rules: rules.iter().map(|rule| (*rule).to_owned()).collect(),
        sort_order,
        user_viewable,
        user_editable,
    }
}

struct Fixture {
    harness: Harness,
    owner: String,
    admin: String,
    server: ServerId,
    egg: EggId,
    node: NodeId,
}

async fn seed_egg(harness: &Harness) -> EggId {
    let egg = harness
        .state
        .eggs
        .create_egg(NewEgg {
            version: "1.0.0".to_owned(),
            name: "Vanilla Minecraft".to_owned(),
            identifier: "vanilla-minecraft".to_owned(),
            author: "support".to_owned(),
            description: "A game server template".to_owned(),
            icon: None,
            docker_images: vec![
                "ghcr.io/example/java:21".to_owned(),
                "ghcr.io/example/java:17".to_owned(),
            ],
            startup_commands: vec![STARTUP.to_owned(), ALT_STARTUP.to_owned()],
            install_script: None,
            config_files: None,
            startup_detection: None,
            stop_command: None,
            log_configuration: None,
            features: Vec::new(),
            file_denylist: Vec::new(),
            force_outgoing_ip: false,
            update_url: None,
            tags: Vec::new(),
            parent_id: None,
        })
        .await
        .expect("creates the egg");
    for spec in [
        variable(
            "JAVA_VERSION",
            "21",
            &["required", "numeric"],
            1,
            true,
            true,
        ),
        variable("RCON_PASSWORD", "secret", &["required"], 2, false, false),
        variable("READ_ONLY", "fixed", &[], 3, true, false),
        variable("OPTIONAL", "hello", &[], 4, true, true),
    ] {
        harness
            .state
            .eggs
            .create_variable(egg.id(), spec)
            .await
            .expect("creates the variable");
    }
    egg.id()
}

async fn seed_second_egg(harness: &Harness) -> EggId {
    let egg = harness
        .state
        .eggs
        .create_egg(NewEgg {
            version: "1.0.0".to_owned(),
            name: "Paper".to_owned(),
            identifier: "paper".to_owned(),
            author: "support".to_owned(),
            description: "A second game server template".to_owned(),
            icon: None,
            docker_images: vec![
                "ghcr.io/example/paper:1".to_owned(),
                "ghcr.io/example/paper:2".to_owned(),
            ],
            startup_commands: vec![PAPER_STARTUP.to_owned()],
            install_script: None,
            config_files: None,
            startup_detection: None,
            stop_command: None,
            log_configuration: None,
            features: Vec::new(),
            file_denylist: Vec::new(),
            force_outgoing_ip: false,
            update_url: None,
            tags: Vec::new(),
            parent_id: None,
        })
        .await
        .expect("creates the egg");
    for spec in [
        variable(
            "JAVA_VERSION",
            "17",
            &["required", "numeric"],
            1,
            true,
            true,
        ),
        variable("EXTRA", "extra-default", &[], 2, true, true),
        variable(
            "RCON_PASSWORD",
            "new-secret",
            &["required"],
            3,
            false,
            false,
        ),
    ] {
        harness
            .state
            .eggs
            .create_variable(egg.id(), spec)
            .await
            .expect("creates the variable");
    }
    egg.id()
}

async fn seed_strict_egg(harness: &Harness) -> EggId {
    let egg = harness
        .state
        .eggs
        .create_egg(NewEgg {
            version: "1.0.0".to_owned(),
            name: "Strict".to_owned(),
            identifier: "strict".to_owned(),
            author: "support".to_owned(),
            description: "A template with a numeric variable".to_owned(),
            icon: None,
            docker_images: vec!["ghcr.io/example/strict:1".to_owned()],
            startup_commands: vec!["strict --opt={{OPTIONAL}}".to_owned()],
            install_script: None,
            config_files: None,
            startup_detection: None,
            stop_command: None,
            log_configuration: None,
            features: Vec::new(),
            file_denylist: Vec::new(),
            force_outgoing_ip: false,
            update_url: None,
            tags: Vec::new(),
            parent_id: None,
        })
        .await
        .expect("creates the egg");
    harness
        .state
        .eggs
        .create_variable(
            egg.id(),
            variable("OPTIONAL", "5", &["numeric"], 1, true, true),
        )
        .await
        .expect("creates the variable");
    egg.id()
}

async fn seed_server(
    harness: &Harness,
    app: &Router,
    cookie: &str,
    node_id: NodeId,
    egg: EggId,
) -> ServerId {
    let free = Allocation::new(
        AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("an address"),
        65500,
    );
    harness
        .servers
        .create_allocation(&free)
        .await
        .expect("stores the free allocation");
    let created = call(
        app,
        "POST",
        cookie,
        "/api/v1/servers",
        Some(serde_json::json!({
            "node_id": node_id.to_string(),
            "name": "game",
            "kind": "game",
            "cores": 2,
            "memory_mb": 1024,
            "disk_gb": 10,
            "egg_id": egg.to_string()
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    let created = json(created).await;
    let server: ServerId = created["id"]
        .as_str()
        .expect("a server id")
        .parse()
        .expect("a UUID");

    let mut stored = harness
        .servers
        .find_by_id(server)
        .await
        .expect("reads")
        .expect("stored");
    stored.mark_running().expect("provisioning runs");
    harness.servers.update(&stored).await.expect("updates");

    let allocation = Allocation::new(
        AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("an address"),
        25565,
    );
    harness
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stores the allocation");
    harness
        .servers
        .bind_allocation(allocation.id(), server)
        .await
        .expect("binds the allocation");
    let mut bound = harness
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("stored");
    bound.set_primary(true);
    harness
        .servers
        .update_allocation(&bound)
        .await
        .expect("updates the allocation");

    server
}

async fn fixture() -> Fixture {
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
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let node = Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");

    let egg = seed_egg(&harness).await;
    let cookie = login(&app, "owner@example.com", "pw").await;
    let server = seed_server(&harness, &app, &cookie, node_id, egg).await;

    Fixture {
        harness,
        owner: cookie,
        admin: login(&app, "admin@example.com", "pw").await,
        server,
        egg,
        node: node_id,
    }
}

#[tokio::test]
async fn startup_read_lists_images_resolved_command_and_viewable_variables() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;

    assert_eq!(body["egg_id"], serde_json::json!(fixture.egg.to_string()));
    assert_eq!(body["image"], "ghcr.io/example/java:21");
    assert_eq!(
        body["images"],
        serde_json::json!(["ghcr.io/example/java:21", "ghcr.io/example/java:17"])
    );
    assert_eq!(body["startup"], STARTUP);
    assert_eq!(
        body["resolved_startup"],
        "java -Xmx1024M -Dport=25565 -Dver=21 -Drcon=<hidden> -Dro=fixed -Dopt=hello -jar server.jar"
    );
    let resolved = body["resolved_startup"].as_str().expect("a command");
    assert!(!resolved.contains("secret"), "the hidden value leaked");

    let variables = body["variables"].as_array().expect("a variable list");
    let envs: Vec<&str> = variables
        .iter()
        .map(|variable| variable["env_variable"].as_str().expect("a name"))
        .collect();
    assert_eq!(envs, ["JAVA_VERSION", "READ_ONLY", "OPTIONAL"]);
    assert_eq!(variables[0]["user_editable"], serde_json::json!(true));
    assert_eq!(variables[1]["user_editable"], serde_json::json!(false));
}

#[tokio::test]
async fn creating_a_game_server_with_an_egg_stores_startup_and_defaults() {
    let fixture = fixture().await;

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");

    assert_eq!(stored.egg_id(), Some(fixture.egg));
    assert_eq!(stored.startup(), Some(STARTUP));
    assert_eq!(stored.spec().image(), "ghcr.io/example/java:21");
    assert_eq!(stored.variable_value("JAVA_VERSION"), Some("21"));
    assert_eq!(stored.variable_value("RCON_PASSWORD"), Some("secret"));
    assert_eq!(stored.node_id(), fixture.node);
}

#[tokio::test]
async fn updating_a_user_editable_variable_stores_it_resolves_it_and_records_activity() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "JAVA_VERSION", "value": "17" })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert!(
        body["resolved_startup"]
            .as_str()
            .expect("a command")
            .contains("-Dver=17")
    );
    let variable = body["variables"]
        .as_array()
        .expect("a variable list")
        .iter()
        .find(|variable| variable["env_variable"] == "JAVA_VERSION")
        .expect("the updated variable");
    assert_eq!(variable["value"], "17");

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.variable_value("JAVA_VERSION"), Some("17"));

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
            .any(|record| record.event() == domain_audit::AuditEvent::ServerStartupUpdate),
        "a startup edit record exists"
    );
}

#[tokio::test]
async fn changing_a_read_only_variable_is_refused_with_400() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "READ_ONLY", "value": "changed" })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.variable_value("READ_ONLY"), Some("fixed"));
}

#[tokio::test]
async fn variable_validation_rules_reject_invalid_values() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "JAVA_VERSION", "value": "latest" })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn blank_value_is_stored_empty() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "OPTIONAL", "value": "" })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let variable = body["variables"]
        .as_array()
        .expect("a variable list")
        .iter()
        .find(|variable| variable["env_variable"] == "OPTIONAL")
        .expect("the updated variable");
    assert_eq!(variable["value"], "");
    assert!(
        body["resolved_startup"]
            .as_str()
            .expect("a command")
            .contains("-Dopt= -jar")
    );
    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.variable_value("OPTIONAL"), Some(""));
}

#[tokio::test]
async fn selecting_an_image_outside_the_egg_is_refused_with_422() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/docker-image", fixture.server),
        Some(serde_json::json!({ "docker_image": "evil/image:latest" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let accepted = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/docker-image", fixture.server),
        Some(serde_json::json!({ "docker_image": "ghcr.io/example/java:17" })),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let body = json(accepted).await;
    assert_eq!(body["image"], "ghcr.io/example/java:17");

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.spec().image(), "ghcr.io/example/java:17");
}

#[tokio::test]
async fn server_patch_image_is_restricted_to_the_egg() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/servers/{}", fixture.server),
        Some(serde_json::json!({ "image": "evil/image:latest" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn startup_command_can_be_selected_from_the_egg() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let invalid = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({ "startup": "rm -rf /" })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let selected = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({ "startup": ALT_STARTUP })),
    )
    .await;
    assert_eq!(selected.status(), StatusCode::OK);
    let body = json(selected).await;
    assert_eq!(body["startup"], ALT_STARTUP);
    assert_eq!(body["resolved_startup"], ALT_STARTUP);
    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.startup(), Some(ALT_STARTUP));
}

#[tokio::test]
async fn startup_edits_are_refused_while_installing() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    stored.start_install().expect("starts installing");
    fixture
        .harness
        .servers
        .update(&stored)
        .await
        .expect("updates");

    let response = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "JAVA_VERSION", "value": "17" })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn changing_the_egg_resets_image_startup_and_variables_to_defaults() {
    let fixture = fixture().await;
    let new_egg = seed_second_egg(&fixture.harness).await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({ "egg_id": new_egg.to_string() })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["egg_id"], serde_json::json!(new_egg.to_string()));
    assert_eq!(body["image"], "ghcr.io/example/paper:1");
    assert_eq!(
        body["images"],
        serde_json::json!(["ghcr.io/example/paper:1", "ghcr.io/example/paper:2"])
    );
    assert_eq!(body["startup"], PAPER_STARTUP);
    assert_eq!(
        body["resolved_startup"],
        "java -Xmx1024M -Dport=25565 -Dver=17 -Dextra=extra-default -Drcon=<hidden> -jar paper.jar"
    );

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.egg_id(), Some(new_egg));
    assert_eq!(stored.spec().image(), "ghcr.io/example/paper:1");
    assert_eq!(stored.startup(), Some(PAPER_STARTUP));
    assert_eq!(stored.variable_value("JAVA_VERSION"), Some("17"));
    assert_eq!(stored.variable_value("EXTRA"), Some("extra-default"));
    assert_eq!(stored.variable_value("RCON_PASSWORD"), Some("new-secret"));
    assert_eq!(stored.variable_value("OPTIONAL"), None);
    assert_eq!(stored.variable_value("READ_ONLY"), None);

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
            .any(|record| record.event() == domain_audit::AuditEvent::ServerEggChange),
        "an egg change record exists"
    );
}

#[tokio::test]
async fn changing_the_egg_can_preserve_matching_variable_values() {
    let fixture = fixture().await;
    let new_egg = seed_second_egg(&fixture.harness).await;
    let app = app(&fixture.harness);

    let changed = call(
        &app,
        "PUT",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup/variable", fixture.server),
        Some(serde_json::json!({ "key": "JAVA_VERSION", "value": "11" })),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);

    let response = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({
            "egg_id": new_egg.to_string(),
            "preserve_variables": true
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["image"], "ghcr.io/example/paper:1");
    assert_eq!(body["startup"], PAPER_STARTUP);
    assert_eq!(
        body["resolved_startup"],
        "java -Xmx1024M -Dport=25565 -Dver=11 -Dextra=extra-default -Drcon=<hidden> -jar paper.jar"
    );

    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.egg_id(), Some(new_egg));
    assert_eq!(stored.variable_value("JAVA_VERSION"), Some("11"));
    assert_eq!(stored.variable_value("EXTRA"), Some("extra-default"));
    assert_eq!(stored.variable_value("RCON_PASSWORD"), Some("secret"));
    assert_eq!(stored.variable_value("OPTIONAL"), None);
}

#[tokio::test]
async fn changing_the_egg_requires_an_administrator() {
    let fixture = fixture().await;
    let new_egg = seed_second_egg(&fixture.harness).await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({ "egg_id": new_egg.to_string() })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.egg_id(), Some(fixture.egg));
    assert_eq!(stored.spec().image(), "ghcr.io/example/java:21");
}

#[tokio::test]
async fn changing_the_egg_rejects_an_unknown_egg() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({ "egg_id": EggId::new().to_string() })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn changing_the_egg_rejects_a_preserved_value_the_new_egg_refuses() {
    let fixture = fixture().await;
    let strict_egg = seed_strict_egg(&fixture.harness).await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/servers/{}/startup", fixture.server),
        Some(serde_json::json!({
            "egg_id": strict_egg.to_string(),
            "preserve_variables": true
        })),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let stored = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(stored.egg_id(), Some(fixture.egg));
    assert_eq!(stored.variable_value("OPTIONAL"), Some("hello"));
}
