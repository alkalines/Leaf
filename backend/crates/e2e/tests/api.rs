//! The API flow end to end, against a stack `just e2e` brought up from scratch.
//!
//! Every step is the one a user performs, through real HTTP and real
//! `WebSockets`: register, log in, read the session, register a node, wait for it
//! to come online, create a server, wait for the worker to provision it, read
//! the stats stream, type into the console, stop and start it, then delete it.
//!
//! The suite talks only to the panel. Nothing here knows that the node behind it
//! is the mock agent, which is what lets the same suite run against real
//! providers later.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

/// How long a step may take before the test names it and fails.
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// The base URL the recipe exports.
fn base_url() -> String {
    std::env::var("E2E_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned())
}

/// The WebSocket form of the same URL.
fn ws_url(path: &str) -> String {
    base_url()
        .replacen("http://", "ws://", 1)
        .replacen("https://", "wss://", 1)
        + path
}

/// A panel client: the base URL, the transport, and the session cookie once
/// there is one.
///
/// The cookie travels in an explicit header rather than a cookie jar because the
/// WebSocket requests cannot use a jar, and one mechanism for both keeps the
/// suite honest about what the panel actually receives.
struct Panel {
    http: reqwest::Client,
    cookie: Option<String>,
}

impl Panel {
    fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(STEP_TIMEOUT)
                .build()
                .expect("a client"),
            cookie: None,
        }
    }

    fn url(path: &str) -> String {
        format!("{}{path}", base_url())
    }

    /// A request with the session attached, when there is one.
    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let request = self.http.request(method, Self::url(path));

        match &self.cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        }
    }

    async fn get_json(&self, path: &str) -> Value {
        self.request(reqwest::Method::GET, path)
            .send()
            .await
            .expect("the request reaches the API")
            .json()
            .await
            .expect("a json document")
    }

    async fn post_json(&self, path: &str, body: Value) -> reqwest::Response {
        self.request(reqwest::Method::POST, path)
            .json(&body)
            .send()
            .await
            .expect("the request reaches the API")
    }

    async fn put_json(&self, path: &str, body: Value) -> reqwest::Response {
        self.request(reqwest::Method::PUT, path)
            .json(&body)
            .send()
            .await
            .expect("the request reaches the API")
    }

    async fn delete(&self, path: &str) -> reqwest::Response {
        self.request(reqwest::Method::DELETE, path)
            .send()
            .await
            .expect("the request reaches the API")
    }

    /// Log in and keep the cookie for every later request.
    async fn login(&mut self, email: &str, password: &str) {
        let response = self
            .post_json(
                "/api/v1/sessions",
                json!({ "identifier": email, "password": password }),
            )
            .await;

        if response.status() != StatusCode::OK {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            panic!("login failed: {status}: {body}");
        }

        let cookie = response
            .headers()
            .get("set-cookie")
            .expect("a session cookie")
            .to_str()
            .expect("an ascii cookie");

        self.cookie = Some(
            cookie
                .split(';')
                .next()
                .expect("the name=value pair")
                .to_owned(),
        );
    }

    fn cookie(&self) -> &str {
        self.cookie.as_deref().expect("logged in")
    }
}

/// Poll `check` until it answers `Some`, naming `what` when it never does.
async fn wait_for<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + STEP_TIMEOUT;

    loop {
        if let Some(value) = check().await {
            return value;
        }

        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );

        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the flow exercises the full user journey in one stack lifecycle"
)]
async fn the_whole_api_flow_works_against_a_fresh_stack() {
    let mut panel = Panel::new();

    // Health first: the recipe already waited for it, but a suite that starts by
    // proving the process answers fails with a clear message instead of a
    // connection error inside a later step.
    wait_for("the API health endpoint", || {
        let http = panel.http.clone();

        async move {
            let response = http
                .get(format!("{}/api/v1/health", base_url()))
                .send()
                .await
                .ok()?;

            response.status().is_success().then_some(())
        }
    })
    .await;

    // Registration: the first account of a clean database administers the panel,
    // which the node step needs.
    let email = "owner@example.com";
    let password = "correct horse battery staple";
    let registered = panel
        .post_json(
            "/api/v1/users",
            json!({ "email": email, "password": password }),
        )
        .await;

    assert_eq!(
        registered.status(),
        StatusCode::CREATED,
        "registration succeeds"
    );
    let account: Value = registered.json().await.expect("an account document");
    assert_eq!(account["email"], email);
    assert_eq!(account["is_admin"], true, "the first account administers");

    panel.login(email, password).await;

    // The session round trip.
    let me = panel.get_json("/api/v1/users/me").await;
    assert_eq!(me["email"], email);

    // A node, which the worker's heartbeat is what turns online. Loopback
    // addresses are refused, so the node is registered under the container's
    // own hostname, which resolves to its interface inside the shared stack.
    let hostname = std::env::var("HOSTNAME").unwrap_or_else(|_| "agent".to_owned());
    let node = panel
        .post_json(
            "/api/v1/nodes",
            json!({
                // The name is the certificate the agent serves; the hostname is
                // where the panel dials it.
                "name": "agent",
                "hostname": hostname,
                "port": 7171,
                "location": "e2e",
                // The mock agent runs as the unprivileged dev user in the
                // toolchain container, so the node's data roots live under a
                // directory it can create.
                "base_directory": "/tmp/leaf-e2e/volumes",
                // The agent serves its data port with the node certificate it
                // enrolls, so the panel's console relay authenticates with its
                // own certificate and no browser ticket is needed.
                "data_endpoint": {
                    "public_base_url": format!("https://{hostname}:7172"),
                    "listen_address": "0.0.0.0:7172",
                    "tls": {
                        "mode": "certificate",
                        "certificate_path": "/workspace/data/e2e-agent-pki/node.pem",
                        "key_path": "/workspace/data/e2e-agent-pki/node-key.pem",
                    },
                    "relay_policy": "fallback",
                },
            }),
        )
        .await;
    assert_eq!(node.status(), StatusCode::CREATED, "the node is registered");
    let node: Value = node.json().await.expect("a node document");
    assert!(
        node.get("push").is_none(),
        "registration does not push before the node enrolls"
    );
    let node_id = node["id"].as_str().expect("a node id").to_owned();

    // The administrator copies the node's generated config.yml to the node;
    // the e2e watcher starts the mock agent from this file.
    let deployment = panel
        .get_json(&format!("/api/v1/nodes/{node_id}/deployment"))
        .await;
    let config_yml = deployment["command"].as_str().expect("a config.yml");
    assert!(config_yml.contains("token_id:"), "{config_yml}");
    assert!(config_yml.contains("ca_certificate:"), "{config_yml}");
    assert!(config_yml.contains("panel_identity:"), "{config_yml}");
    let config_path = std::env::var("E2E_AGENT_CONFIG")
        .unwrap_or_else(|_| "/workspace/data/e2e-agent-config.yml".to_owned());
    std::fs::write(&config_path, config_yml).expect("the node config.yml is written");

    wait_for("the node to come online", || {
        let panel = &panel;
        let path = format!("/api/v1/nodes/{node_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let node: Value = response.json().await.ok()?;

            (node["status"] == "online").then_some(node)
        }
    })
    .await;

    // A free allocation, since creating a server requires one.
    let allocation = panel
        .post_json(
            &format!("/api/v1/nodes/{node_id}/allocations"),
            json!({ "ip": "10.0.0.10", "port": 25565 }),
        )
        .await;
    assert_eq!(
        allocation.status(),
        StatusCode::CREATED,
        "the node has a free allocation"
    );

    // A server on that node, which the worker provisions against the agent.
    let created = panel
        .post_json(
            "/api/v1/servers",
            json!({
                "node_id": node_id,
                "name": "e2e-server",
                "kind": "container",
                "cores": 2,
                "memory_mb": 1024,
                "disk_gb": 10,
                "image": "images:alpine/3.22",
                "backup_limit": 5,
            }),
        )
        .await;

    assert_eq!(
        created.status(),
        StatusCode::ACCEPTED,
        "creation is accepted, not completed"
    );
    let server: Value = created.json().await.expect("a server document");
    let server_id = server["id"].as_str().expect("a server id").to_owned();
    assert_eq!(server["status"], "provisioning");

    wait_for("the server to be running", || {
        let panel = &panel;
        let path = format!("/api/v1/servers/{server_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let server: Value = response.json().await.ok()?;

            (server["status"] == "running").then_some(server)
        }
    })
    .await;

    // The stats stream: the owner receives readings while it is open.
    let mut stats = connect(
        &format!("/api/v1/servers/{server_id}/stats/stream"),
        panel.cookie(),
    )
    .await;
    let frame = tokio::time::timeout(STEP_TIMEOUT, stats.next())
        .await
        .expect("a stats frame arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    let Message::Text(text) = frame else {
        panic!("expected a stats frame, got {frame:?}");
    };
    let reading: Value = serde_json::from_str(&text).expect("a stats document");
    assert_eq!(reading["memory_limit_mb"], 1024, "{reading}");
    drop(stats);

    // The console: what the owner types comes back.
    let mut console = connect(
        &format!("/api/v1/servers/{server_id}/console"),
        panel.cookie(),
    )
    .await;
    console
        .send(Message::Text("hello from e2e".into()))
        .await
        .expect("the console frame is sent");
    let echoed = tokio::time::timeout(STEP_TIMEOUT, console.next())
        .await
        .expect("the echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(
        echoed,
        Message::Binary(b"hello from e2e".to_vec().into()),
        "the console echoes the input"
    );
    drop(console);

    // Power: stop, then start again, and each appears in the history.
    for (action, expected) in [("stop", "stopped"), ("start", "running")] {
        let response = panel
            .post_json(
                &format!("/api/v1/servers/{server_id}/power-actions"),
                json!({ "action": action }),
            )
            .await;

        assert_eq!(
            response.status(),
            StatusCode::ACCEPTED,
            "{action} is accepted"
        );

        wait_for(&format!("the server to be {expected}"), || {
            let panel = &panel;
            let path = format!("/api/v1/servers/{server_id}");

            async move {
                let response = panel
                    .request(reqwest::Method::GET, &path)
                    .send()
                    .await
                    .ok()?;
                let server: Value = response.json().await.ok()?;

                (server["status"] == expected).then_some(())
            }
        })
        .await;
    }

    let history = panel
        .get_json(&format!("/api/v1/servers/{server_id}/power-actions"))
        .await;
    let actions: Vec<&str> = history["data"]
        .as_array()
        .expect("a history list")
        .iter()
        .filter_map(|record| record["action"].as_str())
        .collect();
    assert_eq!(actions, ["stop", "start"], "{history}");

    // The Virtualizor-parity surface, on the same running server and node.
    parity_media_flow(&panel).await;
    parity_storage_flow(&panel, &node_id).await;
    parity_firewall_flow(&panel, &server_id).await;
    parity_backups_flow(&panel, &server_id).await;
    parity_operations_flow(&panel, &server_id, &node_id).await;
    parity_network_flow(&panel, &server_id).await;
    parity_lifecycle_flow(&panel, &server_id).await;

    // Deletion: accepted, then the record is gone.
    let deleted = panel.delete(&format!("/api/v1/servers/{server_id}")).await;
    assert_eq!(deleted.status(), StatusCode::ACCEPTED);

    wait_for("the server to be gone", || {
        let panel = &panel;
        let path = format!("/api/v1/servers/{server_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;

            (response.status() == StatusCode::NOT_FOUND).then_some(())
        }
    })
    .await;

    // The node can go now that nothing hosts it.
    let removed = panel.delete(&format!("/api/v1/nodes/{node_id}")).await;
    assert_eq!(
        removed.status(),
        StatusCode::NO_CONTENT,
        "the node is removable once its servers are gone"
    );
}

/// Wait until a server reaches `expected`, returning its latest document.
async fn wait_for_status(panel: &Panel, server_id: &str, expected: &str) -> Value {
    wait_for(&format!("the server to be {expected}"), || {
        let path = format!("/api/v1/servers/{server_id}");
        let expected = expected.to_owned();

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let server: Value = response.json().await.ok()?;

            (server["status"] == expected).then_some(server)
        }
    })
    .await
}

async fn expect_status(response: reqwest::Response, expected: StatusCode, what: &str) -> Value {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    assert_eq!(status, expected, "{what}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

async fn parity_media_flow(panel: &Panel) {
    let template = expect_status(
        panel
            .post_json(
                "/api/v1/templates",
                json!({
                    "name": "e2e-alpine.qcow2",
                    "distribution": "Alpine",
                    "version": "3.22",
                    "architecture": "x86_64",
                    "format": "qcow2",
                    "kind": "vm",
                    "source": "https://example.test/alpine.qcow2",
                    "source_kind": "url"
                }),
            )
            .await,
        StatusCode::CREATED,
        "template created",
    )
    .await;
    let template_id = template["id"].as_str().expect("a template id");
    let listed = panel.get_json("/api/v1/templates").await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);
    expect_status(
        panel
            .delete(&format!("/api/v1/templates/{template_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "template deleted",
    )
    .await;

    let iso = expect_status(
        panel
            .post_json(
                "/api/v1/isos",
                json!({
                    "name": "e2e-rescue.iso",
                    "distribution": "Debian",
                    "architecture": "x86_64",
                    "source": "https://example.test/rescue.iso",
                    "source_kind": "url"
                }),
            )
            .await,
        StatusCode::CREATED,
        "iso registered",
    )
    .await;
    let iso_id = iso["id"].as_str().expect("an iso id");
    expect_status(
        panel.delete(&format!("/api/v1/isos/{iso_id}")).await,
        StatusCode::NO_CONTENT,
        "iso deleted",
    )
    .await;

    let group = expect_status(
        panel
            .post_json("/api/v1/media-groups", json!({ "name": "e2e-staff" }))
            .await,
        StatusCode::CREATED,
        "media group created",
    )
    .await;
    let group_id = group["id"].as_str().expect("a group id");
    expect_status(
        panel
            .delete(&format!("/api/v1/media-groups/{group_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "media group deleted",
    )
    .await;
}

async fn parity_storage_flow(panel: &Panel, node_id: &str) {
    let pool = expect_status(
        panel
            .post_json(
                "/api/v1/storage/pools",
                json!({ "name": "e2e-pool", "kind": "file", "path": "/var/lib/leaf" }),
            )
            .await,
        StatusCode::CREATED,
        "pool created",
    )
    .await;
    let pool_id = pool["id"].as_str().expect("a pool id");

    let volume = expect_status(
        panel
            .post_json(
                "/api/v1/volumes",
                json!({
                    "name": "e2e-data",
                    "size_gb": 5,
                    "pool_id": pool_id,
                    "format": "raw"
                }),
            )
            .await,
        StatusCode::CREATED,
        "volume created",
    )
    .await;
    let volume_id = volume["id"].as_str().expect("a volume id");

    let resized = expect_status(
        panel
            .post_json(
                &format!("/api/v1/volumes/{volume_id}/resize"),
                json!({ "size_gb": 10 }),
            )
            .await,
        StatusCode::OK,
        "volume resized",
    )
    .await;
    assert_eq!(resized["size_gb"], 10);

    expect_status(
        panel.delete(&format!("/api/v1/volumes/{volume_id}")).await,
        StatusCode::NO_CONTENT,
        "volume deleted",
    )
    .await;
    expect_status(
        panel
            .delete(&format!("/api/v1/storage/pools/{pool_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "pool deleted",
    )
    .await;

    expect_status(
        panel
            .post_json(
                "/api/v1/storage/servers",
                json!({ "name": "e2e-nas", "kind": "ssh", "address": "10.0.0.20" }),
            )
            .await,
        StatusCode::CREATED,
        "storage server registered",
    )
    .await;

    // The mock node reports one pool, so the capacity refresh succeeds and the
    // health refresh returns the node's empty SMART and RAID lists.
    let capacity = panel
        .request(
            reqwest::Method::POST,
            &format!("/api/v1/storage/nodes/{node_id}/capacity"),
        )
        .send()
        .await
        .expect("the request reaches the API");
    assert_eq!(
        capacity.status(),
        StatusCode::NO_CONTENT,
        "capacity refreshed"
    );
}

async fn parity_firewall_flow(panel: &Panel, server_id: &str) {
    let rule = json!({
        "action": "allow",
        "protocol": "tcp",
        "source": "0.0.0.0/0",
        "destination": "0.0.0.0/0",
        "ports": "443"
    });
    let plan = expect_status(
        panel
            .post_json(
                "/api/v1/firewall/plans",
                json!({ "name": "e2e-web", "scope": "admin", "rules": [rule] }),
            )
            .await,
        StatusCode::CREATED,
        "firewall plan created",
    )
    .await;
    let plan_id = plan["id"].as_str().expect("a plan id");

    let applied = expect_status(
        panel
            .post_json(
                &format!("/api/v1/firewall/plans/{plan_id}/apply"),
                json!({ "server_id": server_id }),
            )
            .await,
        StatusCode::OK,
        "firewall plan applied",
    )
    .await;
    assert_eq!(applied["plan_id"], plan_id);

    let current = panel
        .get_json(&format!("/api/v1/servers/{server_id}/firewall"))
        .await;
    assert_eq!(current["plan_id"], plan_id);

    let blocked = panel
        .delete(&format!("/api/v1/firewall/plans/{plan_id}"))
        .await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT, "plan in use");

    expect_status(
        panel
            .delete(&format!("/api/v1/servers/{server_id}/firewall"))
            .await,
        StatusCode::NO_CONTENT,
        "server firewall cleared",
    )
    .await;
    expect_status(
        panel
            .delete(&format!("/api/v1/firewall/plans/{plan_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "firewall plan deleted",
    )
    .await;
}

#[expect(
    clippy::too_many_lines,
    reason = "the backup scenario covers destinations, plans, backup, restore, and panel backups"
)]
async fn parity_backups_flow(panel: &Panel, server_id: &str) {
    let destination = expect_status(
        panel
            .post_json(
                "/api/v1/backups/servers",
                json!({
                    "name": "e2e-local",
                    "kind": "local",
                    "directory": "/tmp",
                    "nodes": []
                }),
            )
            .await,
        StatusCode::CREATED,
        "backup destination registered",
    )
    .await;
    let destination_id = destination["id"].as_str().expect("a destination id");

    let reachable = expect_status(
        panel
            .post_json(
                &format!("/api/v1/backups/servers/{destination_id}/test"),
                json!({}),
            )
            .await,
        StatusCode::OK,
        "destination tested",
    )
    .await;
    assert_eq!(reachable["reachable"], true);

    let plan = expect_status(
        panel
            .post_json(
                "/api/v1/backups/plans",
                json!({
                    "name": "e2e-nightly",
                    "backup_type": "full",
                    "scheme": "always_full",
                    "frequency_cron": "0 2 * * *",
                    "run_time": "02:00",
                    "rotation": 7,
                    "compression": true,
                    "target": destination_id
                }),
            )
            .await,
        StatusCode::CREATED,
        "backup plan created",
    )
    .await;
    let plan_id = plan["id"].as_str().expect("a plan id");

    let backup = expect_status(
        panel
            .post_json(
                "/api/v1/backups",
                json!({
                    "server_id": server_id,
                    "destination_id": destination_id,
                    "backup_type": "full"
                }),
            )
            .await,
        StatusCode::CREATED,
        "manual backup created",
    )
    .await;
    let backup_id = backup["id"].as_str().expect("a backup id").to_owned();

    let completed = wait_for("the manual backup to complete", || {
        let panel = panel;
        let path = format!("/api/v1/backups/{backup_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let backup: Value = response.json().await.ok()?;
            (backup["status"] == "successful").then_some(backup)
        }
    })
    .await;
    assert!(completed["size_bytes"].as_u64().expect("a size") > 0);

    let restored = expect_status(
        panel
            .post_json(&format!("/api/v1/backups/{backup_id}/restore"), json!({}))
            .await,
        StatusCode::OK,
        "backup restored",
    )
    .await;
    assert_eq!(restored["status"], "successful");
    wait_for_status(panel, server_id, "running").await;
    wait_for("the backup to be marked restored", || async {
        let history = panel
            .get_json(&format!("/api/v1/servers/{server_id}/backups"))
            .await;
        history["data"]
            .as_array()
            .and_then(|items| items.first())
            .and_then(|backup| backup["status"].as_str())
            .filter(|status| *status == "restored")
            .map(|status| status.to_owned())
    })
    .await;

    let history = panel
        .get_json(&format!("/api/v1/servers/{server_id}/backups"))
        .await;
    assert_eq!(history["data"].as_array().expect("a list").len(), 1);

    let panel_backup = expect_status(
        panel
            .post_json(
                "/api/v1/backups/panel",
                json!({ "location": "/backups/panel.sql", "size_bytes": 2048 }),
            )
            .await,
        StatusCode::CREATED,
        "panel backup recorded",
    )
    .await;
    assert_eq!(panel_backup["size_bytes"], 2048);

    expect_status(
        panel
            .delete(&format!("/api/v1/backups/plans/{plan_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "backup plan deleted",
    )
    .await;
    expect_status(
        panel
            .delete(&format!("/api/v1/backups/servers/{destination_id}"))
            .await,
        StatusCode::NO_CONTENT,
        "backup destination deleted",
    )
    .await;
}

async fn parity_operations_flow(panel: &Panel, server_id: &str, node_id: &str) {
    let task = expect_status(
        panel
            .post_json(
                "/api/v1/tasks",
                json!({ "task_type": "backup", "subject_kind": "server", "subject_id": server_id }),
            )
            .await,
        StatusCode::CREATED,
        "task queued",
    )
    .await;
    let task_id = task["id"].as_str().expect("a task id");
    expect_status(
        panel
            .post_json(&format!("/api/v1/tasks/{task_id}/start"), json!({}))
            .await,
        StatusCode::OK,
        "task started",
    )
    .await;
    let done = expect_status(
        panel
            .post_json(
                &format!("/api/v1/tasks/{task_id}/succeed"),
                json!({ "result": { "ok": true } }),
            )
            .await,
        StatusCode::OK,
        "task succeeded",
    )
    .await;
    assert_eq!(done["status"], "succeeded");

    let tasks = panel.get_json("/api/v1/tasks").await;
    assert!(
        !tasks["data"].as_array().expect("a page").is_empty(),
        "{tasks}"
    );

    let sample = expect_status(
        panel
            .post_json(
                &format!("/api/v1/nodes/{node_id}/samples"),
                json!({ "metric": "load", "value": 0.5 }),
            )
            .await,
        StatusCode::CREATED,
        "node sample recorded",
    )
    .await;
    assert_eq!(sample["metric"], "load");

    let server_sample = expect_status(
        panel
            .post_json(
                &format!("/api/v1/servers/{server_id}/samples"),
                json!({ "metric": "cpu", "value": 95.0, "sustained_minutes": 10,
                        "cpu_policy": { "enabled": true, "threshold_percent": 90, "window_minutes": 5 } }),
            )
            .await,
        StatusCode::CREATED,
        "server sample recorded",
    )
    .await;
    assert_eq!(server_sample["metric"], "cpu");

    let alerts = panel.get_json("/api/v1/alerts").await;
    let alerts = alerts["data"].as_array().expect("a list");
    assert_eq!(alerts.len(), 1);
    let alert_id = alerts[0]["id"].as_str().expect("an alert id");
    expect_status(
        panel
            .post_json(&format!("/api/v1/alerts/{alert_id}/acknowledge"), json!({}))
            .await,
        StatusCode::OK,
        "alert acknowledged",
    )
    .await;

    let logs = panel.get_json("/api/v1/logs").await;
    assert!(logs["data"].is_array(), "{logs}");
    // The CPU policy suspended the server; lift the suspension and restart it
    // for the flows that follow.
    expect_status(
        panel
            .post_json(&format!("/api/v1/servers/{server_id}/unsuspend"), json!({}))
            .await,
        StatusCode::OK,
        "server unsuspended",
    )
    .await;
    expect_status(
        panel
            .post_json(
                &format!("/api/v1/servers/{server_id}/power-actions"),
                json!({ "action": "start" }),
            )
            .await,
        StatusCode::ACCEPTED,
        "server started after unsuspend",
    )
    .await;
    wait_for_status(panel, server_id, "running").await;
}

#[expect(
    clippy::too_many_lines,
    reason = "the network scenario covers IP pools, VPCs, NAT, and security groups"
)]
async fn parity_network_flow(panel: &Panel, server_id: &str) {
    let pool = expect_status(
        panel
            .post_json(
                "/api/v1/ip-pools",
                json!({
                    "name": "e2e-public",
                    "cidr": "203.0.113.0/28",
                    "gateway": "203.0.113.1"
                }),
            )
            .await,
        StatusCode::CREATED,
        "ip pool created",
    )
    .await;
    let pool_id = pool["id"].as_str().expect("a pool id");
    expect_status(
        panel
            .post_json(
                &format!("/api/v1/ip-pools/{pool_id}/addresses"),
                json!({ "address": "203.0.113.10" }),
            )
            .await,
        StatusCode::OK,
        "address added",
    )
    .await;
    let allocated = expect_status(
        panel
            .post_json(
                &format!("/api/v1/ip-pools/{pool_id}/allocate"),
                json!({ "server_id": server_id }),
            )
            .await,
        StatusCode::OK,
        "address allocated",
    )
    .await;
    assert_eq!(allocated["state"], "assigned");

    let vpc = expect_status(
        panel
            .post_json(
                "/api/v1/vpcs",
                json!({
                    "name": "e2e-backend",
                    "server_group_id": "01a28000-0000-7000-8000-000000000001"
                }),
            )
            .await,
        StatusCode::CREATED,
        "vpc created",
    )
    .await;
    let vpc_id = vpc["id"].as_str().expect("a vpc id");
    let subnet = expect_status(
        panel
            .post_json(
                &format!("/api/v1/vpcs/{vpc_id}/subnets"),
                json!({ "cidr": "10.10.0.0/24", "gateway": "10.10.0.1" }),
            )
            .await,
        StatusCode::OK,
        "vpc subnet added",
    )
    .await;
    let subnet_id = subnet["subnets"][0]["id"].as_str().expect("a subnet id");
    expect_status(
        panel
            .post_json(
                &format!("/api/v1/vpcs/{vpc_id}/nat"),
                json!({ "subnet_id": subnet_id }),
            )
            .await,
        StatusCode::CREATED,
        "nat gateway created",
    )
    .await;

    let group = expect_status(
        panel
            .post_json("/api/v1/security-groups", json!({ "name": "e2e-web" }))
            .await,
        StatusCode::CREATED,
        "security group created",
    )
    .await;
    let group_id = group["id"].as_str().expect("a group id");
    let with_rule = expect_status(
        panel
            .post_json(
                &format!("/api/v1/security-groups/{group_id}/rules"),
                json!({
                    "direction": "ingress",
                    "protocol": "tcp",
                    "cidr": "0.0.0.0/0",
                    "port_min": 80,
                    "port_max": 443,
                    "allow": true
                }),
            )
            .await,
        StatusCode::OK,
        "security rule added",
    )
    .await;
    assert_eq!(with_rule["rules"].as_array().expect("rules").len(), 1);
}

#[expect(
    clippy::too_many_lines,
    reason = "the lifecycle scenario covers hostname, password, notes, config, lock, resize, rebuild, rescue, and disk move"
)]
async fn parity_lifecycle_flow(panel: &Panel, server_id: &str) {
    let path = format!("/api/v1/servers/{server_id}");

    let hostname = expect_status(
        panel
            .put_json(
                &format!("{path}/hostname"),
                json!({ "hostname": "e2e-web.example.com" }),
            )
            .await,
        StatusCode::OK,
        "hostname set",
    )
    .await;
    assert_eq!(hostname["hostname"], "e2e-web.example.com");

    expect_status(
        panel
            .put_json(
                &format!("{path}/root-password"),
                json!({ "root_password": "new-root-password" }),
            )
            .await,
        StatusCode::OK,
        "root password set",
    )
    .await;

    let notes = expect_status(
        panel
            .put_json(
                &format!("{path}/notes"),
                json!({ "notes": "e2e", "tags": ["web"] }),
            )
            .await,
        StatusCode::OK,
        "notes set",
    )
    .await;
    assert_eq!(notes["notes"], "e2e");

    expect_status(
        panel
            .put_json(
                &format!("{path}/configuration"),
                json!({ "boot_order": ["disk", "cdrom"], "cpu_mode": "host-passthrough" }),
            )
            .await,
        StatusCode::OK,
        "configuration set",
    )
    .await;

    let locked = expect_status(
        panel
            .put_json(&format!("{path}/lock"), json!({ "locked": true }))
            .await,
        StatusCode::OK,
        "server locked",
    )
    .await;
    assert_eq!(locked["locked"], true);

    let refused = panel
        .put_json(
            &format!("{path}/hostname"),
            json!({ "hostname": "blocked.example.com" }),
        )
        .await;
    assert_eq!(
        refused.status(),
        StatusCode::CONFLICT,
        "locked server refuses hostname"
    );

    expect_status(
        panel
            .put_json(&format!("{path}/lock"), json!({ "locked": false }))
            .await,
        StatusCode::OK,
        "server unlocked",
    )
    .await;

    let resized = expect_status(
        panel
            .post_json(
                &format!("{path}/resize"),
                json!({ "cores": 4, "memory_mb": 2048, "disk_gb": 20 }),
            )
            .await,
        StatusCode::ACCEPTED,
        "resize accepted",
    )
    .await;
    assert_eq!(resized["status"], "resizing");
    let running = wait_for_status(panel, server_id, "running").await;
    assert_eq!(running["cores"], 4);

    let rebuilt = expect_status(
        panel
            .post_json(
                &format!("{path}/rebuild"),
                json!({ "template": "alpine-3.22", "root_password": "long-enough-password" }),
            )
            .await,
        StatusCode::ACCEPTED,
        "rebuild accepted",
    )
    .await;
    assert_eq!(rebuilt["status"], "installing");
    wait_for_status(panel, server_id, "running").await;

    let rescued = expect_status(
        panel
            .post_json(
                &format!("{path}/rescue"),
                json!({ "password": "rescue-pw" }),
            )
            .await,
        StatusCode::ACCEPTED,
        "rescue enabled",
    )
    .await;
    assert_eq!(rescued["rescue_enabled"], true);
    expect_status(
        panel
            .request(reqwest::Method::DELETE, &format!("{path}/rescue"))
            .send()
            .await
            .expect("the request reaches the API"),
        StatusCode::OK,
        "rescue disabled",
    )
    .await;

    expect_status(
        panel
            .post_json(
                &format!("{path}/migrate-disk"),
                json!({ "from_pool": "local", "to_pool": "local2" }),
            )
            .await,
        StatusCode::ACCEPTED,
        "disk move accepted",
    )
    .await;
}

/// Open a WebSocket with the session cookie the panel issued.
async fn connect(
    path: &str,
    cookie: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(ws_url(
            path,
        ))
        .expect("a websocket request");
    request
        .headers_mut()
        .insert("cookie", cookie.parse().expect("a valid cookie header"));

    let (stream, response) = tokio_tungstenite::connect_async(request)
        .await
        .expect("the upgrade succeeds");
    assert_eq!(
        response.status(),
        StatusCode::SWITCHING_PROTOCOLS,
        "the server upgrades the connection"
    );

    stream
}
