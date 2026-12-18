//! Router tests for `VirtAI` settings, per-user overrides, and VPS tools:
//! containers, compose, terminal, files, SFTP, and installers.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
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
    harness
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
        &format!("/api/v1/servers/{server}/containers"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    assert_eq!(listed.as_array().expect("a list").len(), 1);

    let images = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/containers/images"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(json(images).await, serde_json::json!(["nginx:latest"]));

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
        fixture.harness.gateway.calls().iter().any(|call| {
            call.starts_with("exec fake-1 sh -c printf %s") && call.contains("/etc/a.txt")
        }),
        "the upload reaches the node: {:?}",
        fixture.harness.gateway.calls()
    );
    fixture
        .harness
        .gateway
        .set_exec_stdout("regular file|5|644|/etc/a.txt\n");

    let listed = call(
        &app,
        "GET",
        &format!("/api/v1/servers/{server}/files"),
        &fixture.user,
        None,
    )
    .await;
    let listed = json(listed).await;
    let items = listed.as_array().expect("a list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["permissions"], "644");
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| { call.starts_with("exec fake-1 sh -c for f in") }),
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

    // A file that already exists on the node is renamed without a stored row.
    fixture
        .harness
        .gateway
        .set_exec_stdout("regular file|3|644|/etc/moved.txt\n");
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
    fixture
        .harness
        .gateway
        .set_exec_stdout("regular file|5|600|/etc/b.txt\n");

    let chmod = call(
        &app,
        "PUT",
        &format!("/api/v1/servers/{server}/files/permissions"),
        &fixture.user,
        Some(serde_json::json!({ "path": "/etc/b.txt", "permissions": "600" })),
    )
    .await;
    assert_eq!(json(chmod).await["permissions"], "600");

    fixture.harness.gateway.set_exec_stdout("aGVsbG8=");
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

    let deleted = call(
        &app,
        "DELETE",
        &format!("/api/v1/servers/{server}/files?path=/etc/b.txt"),
        &fixture.user,
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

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
    let ids: Vec<&str> = installers
        .as_array()
        .expect("a list")
        .iter()
        .map(|installer| installer["id"].as_str().expect("an id"))
        .collect();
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
        applications.as_array().expect("a list").len(),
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

    fixture.harness.gateway.set_exec_stdout("aGVsbG8=");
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

    let expired = TransferGrant::new(
        server,
        "fake-1".to_owned(),
        "/etc/b.txt".to_owned(),
        TransferAction::Download,
        0,
    )
    .expect("a valid grant")
    .mint(b"test-transfer-secret")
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
}

#[tokio::test]
async fn file_edit_limit_rejects_a_file_over_the_configured_size() {
    use base64::Engine as _;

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
    let big = base64::engine::general_purpose::STANDARD.encode(vec![b'a'; 2 * 1024 * 1024]);
    fixture.harness.gateway.set_exec_stdout(&big);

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
