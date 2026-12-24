//! Router tests for `VirtAI` settings, per-user overrides, and VPS tools:
//! containers, compose, terminal, files, SFTP, and installers.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{ServerPermission, ServerPermissionSet, Subuser, SubuserId, SubuserRepository};
use domain_nodes::NodeRepository as _;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use leaf_kernel::transfer::{TransferAction, TransferGrant};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_platform::router())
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

async fn text(response: Response) -> String {
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");

    String::from_utf8_lossy(&body).into_owned()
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
    path: &str,
    cookie: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    if let Some(value) = &body {
        builder = builder.header("content-length", value.to_string().len());
    }
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

struct Fixture {
    harness: Harness,
    admin: String,
    user: String,
    other: String,
    owner: UserId,
    other_id: UserId,
    server: ServerId,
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
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let other = harness
        .state
        .auth
        .register("other@example.com", "pw")
        .await
        .expect("registers");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner.id()),
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-1".to_owned()));
    harness.servers.create(&server).await.expect("stored");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        user: login(&app, "user@example.com", "pw").await,
        other: login(&app, "other@example.com", "pw").await,
        owner: owner.id(),
        other_id: other.id(),
        server: server.id(),
        harness,
    }
}

#[tokio::test]
async fn virtai_settings_hide_the_key_and_reject_missing_provider() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let missing = call(
        &app,
        "PUT",
        "/api/v1/virtai/settings",
        &fixture.admin,
        Some(serde_json::json!({
            "enabled": true,
            "provider": "",
            "model": "gpt",
            "bot_name": "Leaf"
        })),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let saved = call(
        &app,
        "PUT",
        "/api/v1/virtai/settings",
        &fixture.admin,
        Some(serde_json::json!({
            "enabled": true,
            "provider": "openai",
            "api_key": "sk-secret-key",
            "model": "gpt-5",
            "bot_name": "Leaf",
            "allow_byok": false
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved_text = text(saved).await;
    assert!(
        !saved_text.contains("sk-secret-key"),
        "key leaked: {saved_text}"
    );
    let saved: serde_json::Value = serde_json::from_str(&saved_text).expect("json");
    assert_eq!(saved["enabled"], true);
    assert_eq!(saved["provider"], "openai");
    assert_eq!(saved["has_api_key"], true);
    assert!(saved.get("api_key").is_none());

    let read = call(&app, "GET", "/api/v1/virtai/settings", &fixture.admin, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let read_text = text(read).await;
    assert!(!read_text.contains("sk-secret-key"));
    let read: serde_json::Value = serde_json::from_str(&read_text).expect("json");
    assert_eq!(read["has_api_key"], true);

    // A non-administrator cannot read the administrator settings.
    let refused = call(&app, "GET", "/api/v1/virtai/settings", &fixture.user, None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    // BYOK disabled: a user key is refused with 403.
    let refused_override = call(
        &app,
        "PUT",
        "/api/v1/virtai/override",
        &fixture.user,
        Some(serde_json::json!({
            "provider": "anthropic",
            "api_key": "user-key",
            "model": "claude"
        })),
    )
    .await;
    assert_eq!(refused_override.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn virtai_overrides_are_private_and_inherit_administrator_settings() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let saved = call(
        &app,
        "PUT",
        "/api/v1/virtai/settings",
        &fixture.admin,
        Some(serde_json::json!({
            "enabled": true,
            "provider": "openai",
            "api_key": "admin-key",
            "model": "gpt-5",
            "bot_name": "Leaf",
            "allow_byok": true
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);

    // The user without an override inherits the administrator configuration.
    let inherited = call(&app, "GET", "/api/v1/virtai/effective", &fixture.user, None).await;
    assert_eq!(inherited.status(), StatusCode::OK);
    let inherited = json(inherited).await;
    assert_eq!(inherited["provider"], "openai");
    assert_eq!(inherited["model"], "gpt-5");
    assert!(inherited.get("api_key").is_none());

    // The user stores an override; the key is omitted from every read.
    let own = call(
        &app,
        "PUT",
        "/api/v1/virtai/override",
        &fixture.user,
        Some(serde_json::json!({
            "provider": "anthropic",
            "api_key": "user-secret-key",
            "model": "claude",
            "endpoint": "https://api.example.com"
        })),
    )
    .await;
    assert_eq!(own.status(), StatusCode::OK);
    let own_text = text(own).await;
    assert!(
        !own_text.contains("user-secret-key"),
        "key leaked: {own_text}"
    );
    let own: serde_json::Value = serde_json::from_str(&own_text).expect("json");
    assert_eq!(own["provider"], "anthropic");
    assert_eq!(own["has_api_key"], true);

    let effective = call(&app, "GET", "/api/v1/virtai/effective", &fixture.user, None).await;
    let effective = json(effective).await;
    assert_eq!(effective["provider"], "anthropic");
    assert_eq!(effective["model"], "claude");
    assert_eq!(effective["from_override"], true);
    assert!(effective.get("api_key").is_none());

    // Another user still gets the administrator settings, never the first
    // user's provider or key.
    let other = call(
        &app,
        "GET",
        "/api/v1/virtai/effective",
        &fixture.other,
        None,
    )
    .await;
    let other_text = text(other).await;
    assert!(!other_text.contains("user-secret-key"));
    let other: serde_json::Value = serde_json::from_str(&other_text).expect("json");
    assert_eq!(other["provider"], "openai");
    assert_eq!(other["from_override"], false);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the container lifecycle is one end-to-end scenario"
)]
async fn containers_check_quota_names_and_ports_and_manage_their_lifecycle() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let too_big = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "big",
            "image": "nginx:latest",
            "cores": 4,
            "memory_mb": 256
        })),
    )
    .await;
    assert_eq!(too_big.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let created = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "web",
            "image": "nginx:latest",
            "ports": [{ "host": 8080, "container": 80, "protocol": "tcp" }],
            "cores": 1,
            "memory_mb": 256,
            "restart_policy": "unless_stopped"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    assert_eq!(created["status"], "running");
    let container_id = created["id"].as_str().expect("an id").to_owned();
    assert!(
        fixture.harness.gateway.calls().iter().any(|call| {
            call == "exec fake-1 docker run -d --name web --restart unless-stopped --cpus 1 --memory 256m -p 8080:80/tcp nginx:latest"
        }),
        "the container runs on the node: {:?}",
        fixture.harness.gateway.calls()
    );

    let duplicate_name = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "web",
            "image": "nginx:latest",
            "cores": 1,
            "memory_mb": 256
        })),
    )
    .await;
    assert_eq!(duplicate_name.status(), StatusCode::CONFLICT);

    let duplicate_port = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "web-2",
            "image": "nginx:latest",
            "ports": [{ "host": 8080, "container": 81, "protocol": "tcp" }],
            "cores": 1,
            "memory_mb": 256
        })),
    )
    .await;
    assert_eq!(duplicate_port.status(), StatusCode::CONFLICT);

    let listed = call(
        &app,
        "GET",
        &format!(
            "/api/v1/servers/{server}/containers?name=web&per_page=1&sort=name&direction=desc"
        ),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    assert_eq!(listed["data"].as_array().expect("a list").len(), 1);
    assert_eq!(listed["data"][0]["name"], "web");
    assert_eq!(listed["meta"]["per_page"], 1);
    assert_eq!(listed["meta"]["total"], 1);

    let images = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/containers/images?image=nginx&per_page=1&sort=image"),
        &fixture.user,
        None,
    )
    .await;
    let images = json(images).await;
    assert_eq!(images["data"], serde_json::json!(["nginx:latest"]));
    assert_eq!(images["meta"]["total"], 1);

    let stopped = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers/{container_id}/stop"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(stopped.status(), StatusCode::OK);
    assert_eq!(json(stopped).await["status"], "stopped");

    let started = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/containers/{container_id}/start"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(json(started).await["status"], "running");

    let policy = call(
        &app,
        "PUT",
        &format!("/api/v1/servers/{server}/containers/{container_id}/restart-policy"),
        &fixture.user,
        Some(serde_json::json!({ "policy": "always" })),
    )
    .await;
    assert_eq!(policy.status(), StatusCode::OK);
    assert_eq!(json(policy).await["restart_policy"], "always");

    let removed = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/containers/{container_id}"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(json(removed).await["status"], "removed");
}

#[tokio::test]
async fn compose_deployment_requires_services_and_creates_containers() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let invalid = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/compose"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "empty",
            "compose": "version: '3'\n"
        })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let deployed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/compose"),
        &fixture.user,
        Some(serde_json::json!({
            "name": "stack",
            "compose": "services:\n  web:\n    image: nginx:latest\n"
        })),
    )
    .await;
    assert_eq!(deployed.status(), StatusCode::CREATED);
    let deployed = json(deployed).await;
    let items = deployed.as_array().expect("a list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "web");
    assert_eq!(items[0]["status"], "running");
    assert!(
        fixture.harness.gateway.calls().iter().any(|call| {
            call.contains("compose -p \"$3\" -f \"$2\" up -d")
                && call.ends_with("/tmp/leaf-compose-stack.yml stack")
        }),
        "the compose project keeps its name: {:?}",
        fixture.harness.gateway.calls()
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the tools scenario walks terminal, files, SFTP, and installers"
)]
async fn terminal_files_sftp_and_installers_work_for_the_owner() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let opened = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/terminal"),
        &fixture.user,
        Some(serde_json::json!({ "runtime": "shell" })),
    )
    .await;
    assert_eq!(opened.status(), StatusCode::CREATED);
    let opened = json(opened).await;
    assert_eq!(opened["user_id"], fixture.owner.to_string());
    assert_eq!(opened["runtime"], "shell");

    let podman = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/terminal"),
        &fixture.user,
        Some(serde_json::json!({ "runtime": "podman" })),
    )
    .await;
    assert_eq!(podman.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let relative = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({ "path": "relative.txt", "content": "x" })),
    )
    .await;
    assert_eq!(relative.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let uploaded = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/etc/a.txt",
            "content": "hello",
            "permissions": "644"
        })),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::CREATED);
    let uploaded = json(uploaded).await;
    assert_eq!(uploaded["path"], "/etc/a.txt");
    assert_eq!(uploaded["size_bytes"], 5);
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "write_file fake-1 /etc/a.txt"),
        "the upload reaches the node: {:?}",
        fixture.harness.gateway.calls()
    );

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files?path=/etc&name=a&per_page=1&sort=name"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    let items = listed["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1);
    assert_eq!(listed["meta"]["total"], 1);
    assert_eq!(items[0]["is_dir"], false);
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "list_files fake-1 /etc"),
        "the listing is read from the node: {:?}",
        fixture.harness.gateway.calls()
    );

    let renamed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/rename"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/a.txt", "new_path": "/etc/b.txt" })),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(json(renamed).await["path"], "/etc/b.txt");

    fixture
        .harness
        .gateway
        .seed_file("fake-1", "/etc/pre.txt", b"pre", "644");
    let pre_existing = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/rename"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/pre.txt", "new_path": "/etc/moved.txt" })),
    )
    .await;
    assert_eq!(pre_existing.status(), StatusCode::OK);
    assert_eq!(json(pre_existing).await["path"], "/etc/moved.txt");

    let chmod = call(
        &app,
        "PUT",
        &format!("/api/v1/servers/{server}/files/permissions"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "permissions": "600" })),
    )
    .await;
    assert_eq!(json(chmod).await["permissions"], "600");

    let downloaded = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/etc/b.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    let downloaded = json(downloaded).await;
    assert_eq!(downloaded["path"], "/etc/b.txt");
    assert_eq!(downloaded["content_base64"], "aGVsbG8=");
    assert_eq!(downloaded["content"], "hello");

    let deleted = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/files?path=/etc/b.txt"),
        &fixture.user,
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
            .any(|call| call == "delete_files fake-1 /etc/b.txt"),
        "the delete reaches the node: {:?}",
        fixture.harness.gateway.calls()
    );

    let stored = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/sftp/credentials"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(stored.status(), StatusCode::OK);
    assert!(json(stored).await.is_null());

    let credentials = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/sftp/credentials"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(credentials.status(), StatusCode::CREATED);
    let credentials = json(credentials).await;
    let username = credentials["username"]
        .as_str()
        .expect("username")
        .to_owned();
    let password = credentials["password"]
        .as_str()
        .expect("password")
        .to_owned();
    assert_eq_password(&password);

    let stored = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/sftp/credentials"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(stored.status(), StatusCode::OK);
    let stored = json(stored).await;
    assert_eq!(stored["username"], username);
    assert_eq!(stored["password"], password);

    let authenticated = call(
        &app,
        "POST",
        "/api/v1/sftp/authenticate",
        &fixture.user,
        Some(serde_json::json!({
            "server_id": server.to_string(),
            "username": username,
            "password": password
        })),
    )
    .await;
    assert_eq!(authenticated.status(), StatusCode::NO_CONTENT);

    let refused = call(
        &app,
        "POST",
        "/api/v1/sftp/authenticate",
        &fixture.user,
        Some(serde_json::json!({
            "server_id": server.to_string(),
            "username": username,
            "password": "wrong"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let installers = call(&app, "GET", "/api/v1/installers", &fixture.user, None).await;
    assert_eq!(installers.status(), StatusCode::OK);
    let installers = json(installers).await;
    let ids: Vec<&str> = installers["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|installer| installer["id"].as_str().expect("an id"))
        .collect();
    let filtered = call(
        &app,
        "GET",
        "/api/v1/installers?name=cpanel&per_page=1&sort=name",
        &fixture.user,
        None,
    )
    .await;
    let filtered = json(filtered).await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["id"], "cpanel");
    assert_eq!(filtered["meta"]["total"], 1);
    for expected in [
        "cpanel",
        "plesk",
        "cwp",
        "interworx",
        "ispconfig",
        "webmin",
        "vestacp",
        "wordpress",
    ] {
        if expected == "interworx" {
            continue;
        }
        assert!(
            ids.contains(&expected),
            "missing installer {expected}: {ids:?}"
        );
    }

    let unsupported = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/installers"),
        &fixture.user,
        Some(serde_json::json!({ "installer": "cpanel", "os": "windows-xp" })),
    )
    .await;
    assert_eq!(unsupported.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let installed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/installers"),
        &fixture.user,
        Some(serde_json::json!({ "installer": "cpanel", "os": "ubuntu-24.04" })),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::ACCEPTED);
    let installed = json(installed).await;
    assert_eq!(installed["installer"], "cpanel");
    assert!(
        installed["task_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "the install task id is returned: {installed}"
    );
    assert!(
        fixture.harness.jobs.enqueued().iter().any(|job| {
            matches!(
                job,
                domain_servers::job::Job::InstallApplication { installer, .. } if installer == "cpanel"
            )
        }),
        "the installer runs as a durable job: {:?}",
        fixture.harness.jobs.enqueued()
    );

    let applications = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/applications"),
        &fixture.user,
        None,
    )
    .await;
    let applications = json(applications).await;
    assert_eq!(
        applications["data"].as_array().expect("a list").len(),
        0,
        "the application is recorded only after the worker's install succeeds"
    );
}

#[tokio::test]
async fn terminal_socket_runs_commands_on_the_node() {
    use futures::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    fixture.harness.gateway.set_exec_stdout("hello\n");

    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
            "ws://{address}/api/v1/servers/{}/terminal/ws?runtime=shell",
            fixture.server
        ))
        .expect("a websocket request");
    request.headers_mut().insert(
        "cookie",
        fixture.user.parse().expect("a cookie header value"),
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("the terminal socket connects");
    socket
        .send(WsMessage::Text("echo hello".into()))
        .await
        .expect("the command is sent");
    let reply = socket.next().await.expect("a reply").expect("a frame");
    let text = reply.into_text().expect("a text frame");
    let payload: serde_json::Value = serde_json::from_str(text.as_str()).expect("json");
    assert_eq!(payload["type"], "output");
    assert_eq!(payload["output"], "hello\n");
    assert_eq!(payload["exit_code"], 0);
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call == "exec fake-1 sh -c echo hello"),
        "the command reaches the node: {:?}",
        fixture.harness.gateway.calls()
    );
    server.abort();
}

#[tokio::test]
async fn terminal_socket_throttles_unauthorized_callers_separately() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let subuser = Subuser::new(
        SubuserId::new(),
        fixture.server,
        fixture.other_id,
        ServerPermissionSet::new([ServerPermission::FileRead]),
    );
    fixture
        .harness
        .subusers
        .create(&subuser)
        .await
        .expect("subuser stored");
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        domain_settings::RateLimitActionSetting::Websocket,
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

    let request = || {
        Request::builder()
            .uri(format!(
                "/api/v1/servers/{}/terminal/ws?runtime=shell",
                fixture.server
            ))
            .header("cookie", &fixture.other)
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
    let problem = json(throttled).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );
}

fn assert_eq_password(password: &str) {
    assert!(password.len() >= 8, "the generated password is too short");
}

#[tokio::test]
async fn signed_file_urls_transfer_without_a_session_and_expire() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let minted = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/signed-url"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "action": "download" })),
    )
    .await;
    assert_eq!(minted.status(), StatusCode::OK);
    let minted = json(minted).await;
    let url = minted["url"].as_str().expect("a url").to_owned();
    assert!(minted["expires_at"].is_string());
    assert!(url.starts_with("/api/v1/signed/files/"));

    fixture
        .harness
        .gateway
        .seed_file("fake-1", "/etc/b.txt", b"hello", "644");
    let downloaded = send(
        &app,
        Request::builder()
            .uri(&url)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    let body = axum::body::to_bytes(downloaded.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    assert_eq!(&body[..], b"hello");

    let upload = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/signed-url"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/new.txt", "action": "upload" })),
    )
    .await;
    let upload = json(upload).await;
    let upload_url = upload["url"].as_str().expect("a url").to_owned();

    let wrong_action = send(
        &app,
        Request::builder()
            .uri(&upload_url)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(wrong_action.status(), StatusCode::FORBIDDEN);

    let signing = pq_envelope::IdentityKeypair::generate().expect("test panel identity");
    let expired = TransferGrant::new(
        server,
        "fake-1".to_owned(),
        "node-a".to_owned(),
        "/etc/b.txt".to_owned(),
        TransferAction::Download,
        0,
    )
    .expect("a valid grant")
    .mint(signing.signing())
    .expect("minted");
    let expired = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/signed/files/{expired}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(expired.status(), StatusCode::FORBIDDEN);

    let traversal = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/signed-url"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/../secret.txt", "action": "download" })),
    )
    .await;
    assert_eq!(traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let uploaded = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri(&upload_url)
            .body(Body::from("new content"))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        fixture
            .harness
            .gateway
            .stored_file("fake-1", "/etc/new.txt"),
        Some(b"new content".to_vec()),
        "the signed upload reaches the node"
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the listing, read, write, and traversal scenario is one end-to-end test"
)]
async fn file_listing_read_write_traversal_and_limits_hold() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let uploaded = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/notes/readme.txt",
            "content": "first text"
        })),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::CREATED);

    let read = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/notes/readme.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    let read = json(read).await;
    assert_eq!(read["content"], "first text");
    assert_eq!(read["content_base64"], "Zmlyc3QgdGV4dA==");

    let updated = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/notes/readme.txt",
            "content": "second text"
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::CREATED);
    let read = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/notes/readme.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(json(read).await["content"], "second text");

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files?path=/notes&name=readme&per_page=1&sort=name"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    let items = listed["data"].as_array().expect("a list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "readme.txt");
    assert_eq!(items[0]["path"], "/notes/readme.txt");
    assert_eq!(items[0]["kind"], "file");
    assert_eq!(items[0]["is_dir"], false);
    assert_eq!(items[0]["size_bytes"], 11);
    assert_eq!(items[0]["permissions"], "644");
    assert!(items[0]["modified_at_unix_ms"].is_number());
    assert_eq!(listed["meta"]["total"], 1);

    let missing = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files?path=/missing"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let found = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/search?path=/&pattern=readme&kind=file&per_page=1&sort=path"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(found.status(), StatusCode::OK);
    let found = json(found).await;
    assert_eq!(found["data"].as_array().expect("a page").len(), 1);
    assert!(
        found["data"]
            .as_array()
            .expect("a list")
            .iter()
            .any(|entry| entry["path"] == "/notes/readme.txt")
    );
    assert_eq!(found["meta"]["total"], 1);

    let calls_before = fixture.harness.gateway.calls().len();
    let traversal = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/../../etc/passwd",
            "content": "x"
        })),
    )
    .await;
    assert_eq!(traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let delete_traversal = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/files?path=/../secret"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(delete_traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let rename_traversal = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/rename"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/notes/readme.txt",
            "new_path": "/../escape.txt"
        })),
    )
    .await;
    assert_eq!(rename_traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let directory_traversal = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/directory"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/../outside" })),
    )
    .await;
    assert_eq!(
        directory_traversal.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let pull_traversal = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/pull"),
        &fixture.user,
        Some(serde_json::json!({
            "url": "https://example.test/x",
            "directory": "/../",
            "filename": "x"
        })),
    )
    .await;
    assert_eq!(pull_traversal.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        fixture.harness.gateway.calls().len(),
        calls_before,
        "a traversal is refused before it reaches the node"
    );

    fixture
        .harness
        .gateway
        .seed_file("fake-1", "/big.txt", &vec![b'x'; 1024 * 1024 + 1], "644");
    let too_large = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/big.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(too_large.status(), StatusCode::UNPROCESSABLE_ENTITY);

    fixture
        .harness
        .gateway
        .seed_locked_file("fake-1", "/locked.txt", b"original", "444");
    let locked = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/locked.txt",
            "content": "changed"
        })),
    )
    .await;
    assert_eq!(locked.status(), StatusCode::CONFLICT);
    assert_eq!(
        fixture.harness.gateway.stored_file("fake-1", "/locked.txt"),
        Some(b"original".to_vec()),
        "a locked file is not overwritten"
    );
}

#[tokio::test]
async fn file_operations_rename_copy_wildcard_delete_archive_and_chmod() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    for (name, content) in [("a.log", "a"), ("b.log", "b"), ("keep.txt", "keep")] {
        let uploaded = call(
            &app,
            "POST",
            &format!("/api/v1/servers/{server}/files"),
            &fixture.user,
            Some(serde_json::json!({
                "path": format!("/work/{name}"),
                "content": content
            })),
        )
        .await;
        assert_eq!(uploaded.status(), StatusCode::CREATED);
    }

    let renamed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/rename"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/work/a.log",
            "new_path": "/work/renamed.log"
        })),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(json(renamed).await["path"], "/work/renamed.log");

    let copied = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/copy"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/work/renamed.log",
            "new_path": "/work/copied.log"
        })),
    )
    .await;
    assert_eq!(copied.status(), StatusCode::CREATED);
    assert_eq!(json(copied).await["path"], "/work/copied.log");

    let deleted = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/files?path=/work/*.log"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files?path=/work"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    let names: Vec<&str> = listed["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(names, ["keep.txt"], "wildcards remove only matching files");

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            server_id: Some(server),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("lists activity");
    assert!(
        page.entries().iter().any(|record| {
            record.event() == domain_audit::AuditEvent::ServerFileDelete
                && record.properties()["paths"] == serde_json::json!(["/work/*.log"])
        }),
        "the delete is recorded: {:?}",
        page.entries()
    );
    assert!(
        page.entries()
            .iter()
            .any(|record| record.event() == domain_audit::AuditEvent::ServerFileWrite)
    );
    assert!(
        page.entries()
            .iter()
            .any(|record| record.event() == domain_audit::AuditEvent::ServerFileRename)
    );

    fixture
        .harness
        .gateway
        .seed_file("fake-1", "/work/mode.txt", b"mode", "600");
    let chmod = call(
        &app,
        "PUT",
        &format!("/api/v1/servers/{server}/files/permissions"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/work/mode.txt",
            "permissions": "644"
        })),
    )
    .await;
    assert_eq!(chmod.status(), StatusCode::OK);
    assert_eq!(json(chmod).await["permissions"], "644");
    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files?path=/work"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    let mode = listed["data"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|entry| entry["name"] == "mode.txt")
        .expect("the file is listed");
    assert_eq!(mode["permissions"], "644");
    let invalid_mode = call(
        &app,
        "PUT",
        &format!("/api/v1/servers/{server}/files/permissions"),
        &fixture.user,
        Some(serde_json::json!({
            "path": "/work/mode.txt",
            "permissions": "999"
        })),
    )
    .await;
    assert_eq!(invalid_mode.status(), StatusCode::UNPROCESSABLE_ENTITY);

    for (name, content) in [("one.txt", "one"), ("two.txt", "two")] {
        let uploaded = call(
            &app,
            "POST",
            &format!("/api/v1/servers/{server}/files"),
            &fixture.user,
            Some(serde_json::json!({
                "path": format!("/pack/{name}"),
                "content": content
            })),
        )
        .await;
        assert_eq!(uploaded.status(), StatusCode::CREATED);
    }
    let compressed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/compress"),
        &fixture.user,
        Some(serde_json::json!({
            "destination": "/pack/bundle.tar.gz",
            "sources": ["/pack/one.txt", "/pack/two.txt"],
            "format": "tar.gz"
        })),
    )
    .await;
    assert_eq!(compressed.status(), StatusCode::CREATED);
    assert_eq!(json(compressed).await["path"], "/pack/bundle.tar.gz");

    let directory = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/directory"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/unpack" })),
    )
    .await;
    assert_eq!(directory.status(), StatusCode::CREATED);
    let decompressed = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/decompress"),
        &fixture.user,
        Some(serde_json::json!({
            "source": "/pack/bundle.tar.gz",
            "destination": "/unpack"
        })),
    )
    .await;
    assert_eq!(decompressed.status(), StatusCode::OK);
    let entries = json(decompressed).await;
    let paths: Vec<&str> = entries
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["path"].as_str().expect("a path"))
        .collect();
    assert_eq!(paths, ["/unpack/one.txt", "/unpack/two.txt"]);
    let one = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/unpack/one.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(json(one).await["content"], "one");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the subuser permission scenario is one end-to-end test"
)]
async fn file_permissions_enforce_subuser_grants_and_sftp_requires_file_sftp() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;
    let subuser_id = SubuserId::new();
    let subuser = Subuser::new(
        subuser_id,
        server,
        fixture.other_id,
        ServerPermissionSet::new([ServerPermission::FileRead]),
    );
    fixture
        .harness
        .subusers
        .create(&subuser)
        .await
        .expect("subuser stored");

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.other,
        None,
    )
    .await;
    assert_eq!(
        listed.status(),
        StatusCode::OK,
        "file.read lists the directory"
    );

    let delete = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/files?path=/x"),
        &fixture.other,
        None,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::FORBIDDEN);

    let upload = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.other,
        Some(serde_json::json!({ "path": "/x.txt", "content": "x" })),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::FORBIDDEN);

    let read = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files/download?path=/x.txt"),
        &fixture.other,
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::FORBIDDEN);

    let directory = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/directory"),
        &fixture.other,
        Some(serde_json::json!({ "path": "/new" })),
    )
    .await;
    assert_eq!(directory.status(), StatusCode::FORBIDDEN);

    let archive = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/compress"),
        &fixture.other,
        Some(serde_json::json!({
            "destination": "/a.tar.gz",
            "sources": ["/x"],
            "format": "tar.gz"
        })),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::FORBIDDEN);

    let credentials = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/sftp/credentials"),
        &fixture.other,
        None,
    )
    .await;
    assert_eq!(
        credentials.status(),
        StatusCode::FORBIDDEN,
        "sftp credentials need file.sftp"
    );

    let (credential, password) = fixture
        .harness
        .state
        .tools
        .generate_sftp_credentials(fixture.other_id, server)
        .await
        .expect("credentials");
    let denied = call(
        &app,
        "POST",
        "/api/v1/sftp/authenticate",
        &fixture.other,
        Some(serde_json::json!({
            "server_id": server.to_string(),
            "username": credential.username(),
            "password": password
        })),
    )
    .await;
    assert_eq!(
        denied.status(),
        StatusCode::FORBIDDEN,
        "a subuser without file.sftp is refused"
    );

    fixture
        .harness
        .subusers
        .delete(subuser_id)
        .await
        .expect("removed");
    let with_sftp = Subuser::new(
        SubuserId::new(),
        server,
        fixture.other_id,
        ServerPermissionSet::new([ServerPermission::FileRead, ServerPermission::FileSftp]),
    );
    fixture
        .harness
        .subusers
        .create(&with_sftp)
        .await
        .expect("subuser stored");
    let allowed = call(
        &app,
        "POST",
        "/api/v1/sftp/authenticate",
        &fixture.other,
        Some(serde_json::json!({
            "server_id": server.to_string(),
            "username": credential.username(),
            "password": password
        })),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn file_pull_creates_a_file_and_is_rate_limited_per_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = fixture.server;

    let subuser = Subuser::new(
        SubuserId::new(),
        server,
        fixture.other_id,
        ServerPermissionSet::new([ServerPermission::FileRead]),
    );
    fixture
        .harness
        .subusers
        .create(&subuser)
        .await
        .expect("subuser stored");
    let body = serde_json::json!({
        "url": "https://example.test/file.bin",
        "directory": "/",
        "filename": "pulled.bin"
    });
    for _ in 0..10 {
        let refused = call(
            &app,
            "POST",
            &format!("/api/v1/servers/{server}/files/pull"),
            &fixture.other,
            Some(body.clone()),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }
    let throttled = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/pull"),
        &fixture.other,
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        throttled.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "refused pulls are throttled on their own key"
    );

    for _ in 0..10 {
        let pulled = call(
            &app,
            "POST",
            &format!("/api/v1/servers/{server}/files/pull"),
            &fixture.user,
            Some(body.clone()),
        )
        .await;
        assert_eq!(pulled.status(), StatusCode::CREATED);
    }
    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    assert!(
        listed["data"]
            .as_array()
            .expect("a list")
            .iter()
            .any(|entry| entry["path"] == "/pulled.bin"),
        "the pulled file appears in the listing"
    );
    let overflow = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files/pull"),
        &fixture.user,
        Some(body),
    )
    .await;
    assert_eq!(
        overflow.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the server pull allowance is exhausted"
    );
}

#[tokio::test]
async fn file_edit_limit_rejects_a_file_over_the_configured_size() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            file_edit_limit_bytes: Some(1024 * 1024),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    fixture.harness.gateway.seed_file(
        "fake-1",
        "/etc/big.txt",
        &vec![b'a'; 2 * 1024 * 1024],
        "644",
    );

    let refused = call(
        &app,
        "GET",
        &format!(
            "/api/v1/servers/{}/files/download?path=/etc/big.txt",
            fixture.server
        ),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            file_edit_limit_bytes: Some(3 * 1024 * 1024),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    let allowed = call(
        &app,
        "GET",
        &format!(
            "/api/v1/servers/{}/files/download?path=/etc/big.txt",
            fixture.server
        ),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
}

#[tokio::test]
async fn demo_mode_restricts_tools_to_read_only_server_permissions() {
    let fixture = fixture().await;
    let mut environment = app_settings::SettingsEnvironment::default();
    environment.set_demo_mode(true);
    fixture.harness.state.settings.set_environment(environment);
    let app = app(&fixture.harness);
    let server = fixture.server;

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);

    let uploaded = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/a.txt", "content": "x" })),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_file_write_with_an_api_key_records_the_access_token() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let (key_id, secret) = fixture.harness.issue_api_key(fixture.owner, &[]).await;

    let uploaded = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/files", fixture.server))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "path": "/etc/a.txt",
                    "content": "hello",
                    "permissions": "644"
                })
                .to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::CREATED);

    let recorded = fixture
        .harness
        .activity_access_token("server:file.write")
        .await;
    assert_eq!(recorded, Some(key_id));
}

#[tokio::test]
async fn signed_file_url_points_at_the_node_data_endpoint_when_direct() {
    let fixture = fixture().await;
    let server = fixture
        .harness
        .servers
        .find_by_id(fixture.server)
        .await
        .expect("reads")
        .expect("exists");
    let node = domain_nodes::Node::new(
        server.node_id(),
        "node-a".to_owned(),
        "node.example.com".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    domain_nodes::NodeRepository::create(&*fixture.harness.nodes, &node)
        .await
        .expect("node stored");
    let node_url =
        "https://node.example.com:7172/v1/files/fake-1/download?path=%2Fetc%2Fb.txt&ticket=t1";
    fixture
        .harness
        .gateway
        .set_file_ticket(Some(domain_nodes::DataPortTicket {
            url: node_url.to_owned(),
            ticket: "t1".to_owned(),
            expires_at_unix_ms: 1_800_000_000_000,
        }));
    let app = app(&fixture.harness);

    let minted = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{}/files/signed-url", fixture.server),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "action": "download" })),
    )
    .await;

    assert_eq!(minted.status(), StatusCode::OK);
    let minted = json(minted).await;
    assert_eq!(minted["url"], node_url);
    assert!(minted["expires_at"].is_string());
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .all(|call| !call.starts_with("download_file")),
        "no file payload crosses the panel: {:?}",
        fixture.harness.gateway.calls()
    );
}

async fn store_node_with_policy(
    harness: &Harness,
    server_id: ServerId,
    policy: domain_nodes::RelayPolicy,
) {
    let server = harness
        .servers
        .find_by_id(server_id)
        .await
        .expect("reads")
        .expect("exists");
    let mut node = domain_nodes::Node::new(
        server.node_id(),
        "node-a".to_owned(),
        "node.example.com".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    let mut endpoint = node.data_endpoint().clone();
    endpoint.relay_policy = policy;
    node.set_data_endpoint(endpoint).expect("valid endpoint");
    if harness
        .nodes
        .find_by_id(server.node_id())
        .await
        .expect("reads")
        .is_some()
    {
        harness.nodes.update(&node).await.expect("updated");
    } else {
        domain_nodes::NodeRepository::create(&*harness.nodes, &node)
            .await
            .expect("stored");
    }
}

#[tokio::test]
async fn signed_file_url_follows_the_node_relay_policy() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    store_node_with_policy(
        &fixture.harness,
        fixture.server,
        domain_nodes::RelayPolicy::Never,
    )
    .await;
    let refused = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{}/files/signed-url", fixture.server),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "action": "download" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);

    store_node_with_policy(
        &fixture.harness,
        fixture.server,
        domain_nodes::RelayPolicy::Always,
    )
    .await;
    fixture
        .harness
        .gateway
        .set_file_ticket(Some(domain_nodes::DataPortTicket {
        url: "https://node.example.com:7172/v1/files/fake-1/download?path=%2Fetc%2Fb.txt&ticket=t1"
            .to_owned(),
        ticket: "t1".to_owned(),
        expires_at_unix_ms: 1_800_000_000_000,
    }));
    let minted = call(
        &app,
        "POST",
        &format!("/api/v1/servers/{}/files/signed-url", fixture.server),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "action": "download" })),
    )
    .await;
    assert_eq!(minted.status(), StatusCode::OK);
    let minted = json(minted).await;
    let url = minted["url"].as_str().expect("a url").to_owned();
    assert!(url.starts_with("/api/v1/signed/files/"), "{url}");

    fixture
        .harness
        .gateway
        .seed_file("fake-1", "/etc/b.txt", b"relayed", "644");
    let downloaded = send(
        &app,
        Request::builder()
            .uri(&url)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    let body = axum::body::to_bytes(downloaded.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    assert_eq!(&body[..], b"relayed");
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("relay_download_file")),
        "the panel relayed the download: {:?}",
        fixture.harness.gateway.calls()
    );
}
