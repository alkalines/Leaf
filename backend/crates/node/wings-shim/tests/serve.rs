//! A one-off shim for the node's integration run: serves the Wings remote
//! contract with one game server, so Wings boots against it.
//!
//! This is the manual half of task 4.1. It is a test binary, not part of the
//! product: the agent owns the real shim, and this exists to prove the captured
//! contract against the real fork before trusting it.
//!
//! Run on the node: `cargo test -p wings-shim --test serve -- --ignored --nocapture`

use wings_shim::{
    Credentials, GameRuntimeSpec, InstallScript, RuntimeResources, ServerRecord, Shim,
};

#[tokio::test]
#[ignore = "serves a shim for a manual Wings run"]
async fn serve_one_game_server() {
    let shim = Shim::new(Credentials::new("leaf-dev-node", "leaf-dev-token"));
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    shim.put(ServerRecord {
        uuid: uuid.to_owned(),
        kind: agent_core::kind::InstanceKind::Game,
        resources: RuntimeResources {
            cores: 1,
            memory_mb: 512,
            disk_gb: 5,
        },
        image: "alpine:3.22".to_owned(),
        network_addresses: vec!["0.0.0.0:25565".to_owned()],
        runtime: GameRuntimeSpec {
            settings: serde_json::json!({
                "uuid": uuid,
                "id": 1,
                "meta": { "name": "leaf-smoke" },
                "suspended": false,
                "invocation": "echo hello from wings",
                "skip_egg_scripts": false,
                "environment": { "SERVER_MEMORY": "512", "SERVER_PORT": "25565" },
                "labels": {},
                "allocations": { "default": { "ip": "0.0.0.0", "port": 25565 } },
                "build": {
                    "memory_limit": 512,
                    "swap": 0,
                    "io_weight": 500,
                    "cpu_limit": 100,
                    "disk_space": 5120,
                    "threads": "",
                    "oom_killer": false,
                },
                "crash_detection_enabled": false,
                "mounts": [],
                "egg": { "id": 1, "file_denylist": [] },
                "container": { "image": "alpine:3.22" },
            }),
            process_configuration: serde_json::json!({
                "startup": { "done": [], "user_interaction": [], "strip_ansi": false },
                "stop": { "type": "command", "value": "stop" },
                "configs": [],
            }),
            install: InstallScript {
                container_image: "alpine:3.22".to_owned(),
                entrypoint: "ash".to_owned(),
                script: "echo installed".to_owned(),
            },
        },
        state: agent_core::state::InstanceState::Stopped,
    });

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8081")
        .await
        .expect("the shim binds");

    println!("wings-shim listening on 127.0.0.1:8081 with {uuid}");

    axum::serve(listener, shim.router())
        .await
        .expect("the shim serves");
}
