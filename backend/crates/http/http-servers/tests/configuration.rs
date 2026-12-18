//! Router tests for the provider-facing server configuration document:
//! resolved config files, conditional replacements, stop signal, startup
//! detection, log configuration, environment, and mounts.

use std::collections::BTreeMap;

use app_eggs::NewEgg;
use app_mounts::NewMount;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_eggs::{ConfigFile, ConfigReplacement, LogConfiguration, StartupDetection};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_servers::{Allocation, ServerRepository};
use http_core::testing::Harness;
use leaf_kernel::id::{AllocationId, EggId, NodeId, ServerId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

const STARTUP: &str =
    "java -Xmx{{SERVER_MEMORY}}M -Dport={{SERVER_PORT}} -Dmotd={{MOTD}} -jar server.jar";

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

struct Fixture {
    harness: Harness,
    admin: String,
    server: ServerId,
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
            docker_images: vec!["ghcr.io/example/java:21".to_owned()],
            startup_commands: vec![STARTUP.to_owned()],
            install_script: None,
            config_files: Some(vec![
                ConfigFile {
                    path: "empty.properties".to_owned(),
                    parser: "properties".to_owned(),
                    find: BTreeMap::new(),
                },
                ConfigFile {
                    path: "server.properties".to_owned(),
                    parser: "properties".to_owned(),
                    find: BTreeMap::from([
                        (
                            "motd".to_owned(),
                            ConfigReplacement::Value("{{MOTD}}".to_owned()),
                        ),
                        (
                            "difficulty".to_owned(),
                            ConfigReplacement::Conditional(BTreeMap::from([
                                ("easy".to_owned(), "0".to_owned()),
                                ("hard".to_owned(), "3".to_owned()),
                            ])),
                        ),
                    ]),
                },
            ]),
            startup_detection: Some(StartupDetection {
                done: vec!["Done (".to_owned()],
                strip_ansi: true,
            }),
            stop_command: Some("^SIGTERM".to_owned()),
            log_configuration: Some(LogConfiguration {
                location: Some("logs/latest.log".to_owned()),
                directory: Some("logs".to_owned()),
            }),
            features: Vec::new(),
            file_denylist: Vec::new(),
            force_outgoing_ip: false,
            update_url: None,
            tags: Vec::new(),
            parent_id: None,
        })
        .await
        .expect("creates the egg");
    for (env_variable, default_value, sort_order) in
        [("MOTD", "default", 1), ("DIFFICULTY", "hard", 2)]
    {
        harness
            .state
            .eggs
            .create_variable(
                egg.id(),
                app_eggs::NewEggVariable {
                    name: env_variable.to_owned(),
                    description: String::new(),
                    env_variable: env_variable.to_owned(),
                    default_value: default_value.to_owned(),
                    rules: Vec::new(),
                    sort_order,
                    user_viewable: true,
                    user_editable: true,
                },
            )
            .await
            .expect("creates the variable");
    }
    egg.id()
}

#[expect(
    clippy::too_many_lines,
    reason = "the fixture assembles the node, egg, server, allocation, and mount in one place"
)]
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

    let egg = seed_egg(&harness).await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let created = call(
        &app,
        "POST",
        &admin_cookie,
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
    let server: ServerId = json(created).await["id"]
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
    stored.set_variable("MOTD", "hello");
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

    let mount = harness
        .state
        .mounts
        .create(
            NewMount {
                name: "shared".to_owned(),
                description: None,
                source: "/srv/shared".to_owned(),
                target: "/mnt/shared".to_owned(),
                read_only: true,
                user_mountable: false,
            },
            None,
        )
        .await
        .expect("creates the mount");
    harness
        .state
        .mounts
        .add_node(mount.id(), node_id, None)
        .await
        .expect("associates the node");
    harness
        .state
        .mounts
        .add_egg(mount.id(), egg, None)
        .await
        .expect("associates the egg");

    Fixture {
        harness,
        admin: admin_cookie,
        server,
    }
}

#[tokio::test]
async fn node_configuration_contains_process_configuration_and_mounts() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/servers/{}/node-configuration", fixture.server),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;

    assert_eq!(body["image"], "ghcr.io/example/java:21");
    assert_eq!(
        body["startup"],
        "java -Xmx1024M -Dport=25565 -Dmotd=hello -jar server.jar"
    );
    assert_eq!(body["environment"]["SERVER_MEMORY"], "1024");
    assert_eq!(body["environment"]["SERVER_PORT"], "25565");
    assert_eq!(body["environment"]["SERVER_IP"], "10.0.0.5");
    assert_eq!(body["environment"]["MOTD"], "hello");

    let process = &body["process_configuration"];
    assert_eq!(process["startup"]["done"], serde_json::json!(["Done ("]));
    assert_eq!(process["startup"]["strip_ansi"], true);
    assert_eq!(
        process["startup"]["user_interaction"],
        serde_json::json!([])
    );
    assert_eq!(process["stop"]["type"], "signal");
    assert_eq!(process["stop"]["value"], "SIGTERM");
    assert_eq!(process["log_configuration"]["location"], "logs/latest.log");
    assert_eq!(process["log_configuration"]["directory"], "logs");

    let configs = process["configs"].as_array().expect("configs");
    assert_eq!(configs.len(), 1, "the malformed entry is skipped");
    assert_eq!(configs[0]["file"], "server.properties");
    assert_eq!(configs[0]["parser"], "properties");
    let replacements = configs[0]["replace"].as_array().expect("replacements");
    assert_eq!(replacements.len(), 2);
    let motd = replacements
        .iter()
        .find(|entry| entry["match"] == "motd")
        .expect("the motd replacement");
    assert_eq!(motd["replace_with"], "hello");
    let difficulty = replacements
        .iter()
        .find(|entry| entry["match"] == "difficulty")
        .expect("the difficulty replacement");
    assert_eq!(difficulty["replace_with"], "3");

    let mounts = body["mounts"].as_array().expect("mounts");
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0]["source"], "/srv/shared");
    assert_eq!(mounts[0]["target"], "/mnt/shared");
    assert_eq!(mounts[0]["read_only"], true);
}

#[tokio::test]
async fn node_configuration_requires_an_administrator() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    fixture
        .harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let owner = login(&app, "owner@example.com", "pw").await;

    let response = call(
        &app,
        "GET",
        &owner,
        &format!("/api/v1/servers/{}/node-configuration", fixture.server),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
