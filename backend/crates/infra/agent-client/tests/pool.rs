//! The `NodeGateway` contract, run against a pool talking to a spawned mock agent
//! over mTLS, plus the reconnection behaviour the spec requires.

use std::sync::Arc;

use agent_client::{AgentPool, NodeAddress, PkiMaterial};
use domain_nodes::gateway::{NodeGateway, NodeGatewayParity, run_contract};
use leaf_kernel::id::NodeId;
use pki::CertificateAuthority;
use tempfile::TempDir;

/// Everything the test needs from a running agent.
struct Agent {
    port: u16,
    pki: TempDir,
    handle: tokio::task::JoinHandle<()>,
}

impl Agent {
    fn address(&self) -> NodeAddress {
        NodeAddress {
            host: "127.0.0.1".to_owned(),
            port: self.port,
            server_name: "node-1".to_owned(),
        }
    }
}

/// The instance request the configuration test creates.
fn game_request() -> domain_nodes::gateway::InstanceRequest {
    domain_nodes::gateway::InstanceRequest {
        kind: "game".to_owned(),
        cores: 1,
        memory_mb: 512,
        disk_gb: 5,
        image: "alpine".to_owned(),
        template_id: None,
        iso_id: None,
        skip_install_scripts: false,
        extras: std::collections::BTreeMap::new(),
    }
}

/// Issue the certificates, start the agent on a free port, and wait for it.
async fn start_agent() -> Agent {
    let pki = TempDir::new().expect("a temporary PKI directory");
    let ca = CertificateAuthority::init(pki.path()).expect("a new CA");
    ca.issue_node_cert("node-1").expect("a node certificate");
    ca.issue_panel_client_cert("panel")
        .expect("a client certificate");

    let port = free_port().await;
    let handle = spawn_agent(pki.path().to_path_buf(), port);

    Agent { port, pki, handle }
}

/// Bind a port, close it, and hand the number out; the agent takes it next.
async fn free_port() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");

    listener.local_addr().expect("an address").port()
}

/// Run the agent binary against `pki` on `port`.
fn spawn_agent(pki: std::path::PathBuf, port: u16) -> tokio::task::JoinHandle<()> {
    let bind = format!("127.0.0.1:{port}");

    tokio::spawn(async move {
        let output = tokio::process::Command::new(agent_binary())
            .env("AGENT_BIND", &bind)
            .env("AGENT_PKI_DIR", pki)
            .env("AGENT_NODE_ID", "node-1")
            .env("AGENT_PROVIDER", "mock")
            .output()
            .await;

        if let Ok(output) = output
            && !output.status.success()
        {
            eprintln!(
                "agent exited: {}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }
    })
}

/// Where cargo put the agent binary.
///
/// This runner places test binaries under `target/debug/build/<crate>/<hash>/out`,
/// so the agent is not a sibling; it sits at the first ancestor that holds it.
fn agent_binary() -> std::path::PathBuf {
    if let Ok(explicit) = std::env::var("LEAF_AGENT_BIN") {
        return std::path::PathBuf::from(explicit);
    }

    let exe = std::env::current_exe().expect("the test binary path");
    for ancestor in exe.ancestors().skip(1) {
        let candidate = ancestor.join("leaf-agent");
        if candidate.is_file() {
            return candidate;
        }
    }

    panic!(
        "leaf-agent is not next to any ancestor of {}",
        exe.display()
    );
}

/// Wait until the agent answers a TCP connection, or give up.
async fn wait_for(port: u16) {
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return;
        }

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    panic!("the agent never listened on {port}");
}

fn material(agent: &Agent) -> PkiMaterial {
    PkiMaterial::load(agent.pki.path()).expect("the panel material")
}

#[tokio::test]
async fn the_pool_honours_the_node_gateway_contract() {
    let agent = start_agent().await;
    wait_for(agent.port).await;

    let address = agent.address();
    let pki = material(&agent);

    // The suite names the node each case should answer for; the pool is built
    // per case, so each case dials its own connection. The cache under test is
    // exercised by the reconnection test below.
    run_contract(move |known| {
        let address = address.clone();
        let pki = pki.clone();

        Arc::new(AgentPool::new(
            pki,
            Arc::new(move |node| {
                let address = address.clone();

                Box::pin(async move { Ok((node == known).then_some(address)) })
            }),
        ))
    })
    .await;

    agent.handle.abort();
}

#[tokio::test]
async fn a_call_after_the_agent_restarts_succeeds() {
    let agent = start_agent().await;
    wait_for(agent.port).await;

    let node = NodeId::new();
    let address = agent.address();
    let gateway = AgentPool::new(
        material(&agent),
        Arc::new(move |id| {
            let address = address.clone();

            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    );

    gateway.info(node).await.expect("the first call connects");
    assert_eq!(gateway.connected().await, 1);

    // The agent goes away: the pooled channel is now dead.
    agent.handle.abort();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), agent.handle).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    // And comes back on the same port.
    let restarted = spawn_agent(agent.pki.path().to_path_buf(), agent.port);
    wait_for(agent.port).await;

    let info = gateway
        .info(node)
        .await
        .expect("the pool reconnects and the call succeeds");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));

    restarted.abort();
}

#[tokio::test]
async fn firewall_target_reaches_the_agent() {
    let agent = start_agent().await;
    wait_for(agent.port).await;
    let node = NodeId::new();
    let address = agent.address();
    let gateway = AgentPool::new(
        material(&agent),
        Arc::new(move |id| {
            let address = address.clone();

            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    );
    let target = domain_nodes::gateway::FirewallTargetSpec {
        kind: "vm".to_owned(),
        public_ip: Some("203.0.113.10".to_owned()),
        public_ipv6: Some("2001:db8::10".to_owned()),
        public_ipv6_prefix: Some("2001:db8:1:2::/64".to_owned()),
    };
    let rules = [domain_nodes::gateway::FirewallRuleSpec {
        action: "allow".to_owned(),
        protocol: "tcp".to_owned(),
        source: "0.0.0.0/0".to_owned(),
        destination: "0.0.0.0/0".to_owned(),
        ports: "3389".to_owned(),
    }];

    gateway
        .apply_firewall(node, "vm-1", &target, &rules)
        .await
        .expect("the firewall target crosses the wire");
    gateway
        .remove_firewall(node, "vm-1")
        .await
        .expect("bypass crosses the wire");

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_wires_configuration_install_logs_and_backup_download() {
    use domain_nodes::gateway::{
        CreateBackupSpec, InstanceAllocation, InstanceConfiguration, InstanceMount,
        NodeGatewayParity,
    };

    let agent = start_agent().await;
    wait_for(agent.port).await;
    let node = NodeId::new();
    let address = agent.address();
    let gateway = AgentPool::new(
        material(&agent),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    );

    let id = gateway
        .create_instance(node, &game_request())
        .await
        .expect("the mock creates the instance");
    let configuration = InstanceConfiguration {
        cores: 2,
        memory_mb: 2048,
        disk_gb: 10,
        image: "alpine".to_owned(),
        environment: std::collections::BTreeMap::from([(
            "SERVER_MEMORY".to_owned(),
            "2048".to_owned(),
        )]),
        startup: "run".to_owned(),
        allocations: vec![InstanceAllocation {
            id: "allocation-1".to_owned(),
            ip: "10.0.0.5".to_owned(),
            port: 25565,
            primary: true,
        }],
        mounts: vec![InstanceMount {
            source: "/srv".to_owned(),
            target: "/data".to_owned(),
            read_only: false,
        }],
        process_configuration: "{}".to_owned(),
        extras: std::collections::BTreeMap::from([("name".to_owned(), "mine".to_owned())]),
    };
    gateway
        .update_instance_config(node, &id, &configuration)
        .await
        .expect("the configuration is applied");
    gateway
        .run_install_script(node, &id)
        .await
        .expect("the install script runs");
    let logs = gateway
        .install_logs(node, &id)
        .await
        .expect("the install logs are returned");
    assert!(logs.contains("install script ran"), "{logs}");
    gateway
        .set_suspended(node, &id, true)
        .await
        .expect("the suspension reaches the node");

    let archive = gateway
        .create_backup(
            node,
            &id,
            &CreateBackupSpec {
                backup_id: "backup-1".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: Vec::new(),
                include_configuration: false,
                configuration: Vec::new(),
                store: domain_nodes::gateway::BackupStore {
                    schema: "node_local".to_owned(),
                    configuration: std::collections::BTreeMap::new(),
                    location: String::new(),
                },
            },
        )
        .await
        .expect("the mock creates the backup");
    let stored = domain_nodes::gateway::BackupStore {
        schema: "node_local".to_owned(),
        configuration: std::collections::BTreeMap::new(),
        location: archive.location,
    };
    let bytes = gateway
        .download_backup(node, &id, "backup-1", &stored)
        .await
        .expect("the archive downloads");
    assert!(bytes.starts_with(b"mock-backup:"), "{bytes:?}");

    agent.handle.abort();
}
