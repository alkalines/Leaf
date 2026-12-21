//! The `NodeGateway` contract, run against a pool talking to a spawned mock agent
//! over mTLS, plus the reconnection behaviour the spec requires.

use std::sync::Arc;

use agent_client::{AgentPool, NodeAddress, PkiMaterial};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain_nodes::gateway::{
    CapabilityOperation, CapabilityScope, InstanceKind, InstanceRef, InstanceState,
    NodeFirewallGateway, NodeInstanceGateway, NodeResourceGateway, NodeSystemGateway, run_contract,
};
use ed25519_dalek::SigningKey;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantPublicKey};
use leaf_kernel::id::NodeId;
use node_protocol::tunnel::{TunnelKind, TunnelOpenPayload, TunnelRejectedPayload};
use node_protocol::{
    BinaryFrame, ControlKind, ControlMessage, MAX_CONTROL_BYTES, MAX_FRAME_CHUNK_BYTES,
    ProtocolMessage,
};
use pki::CertificateAuthority;
use pq_envelope::{NodePublicKey, NodeStaticKey};
use serde_json::json;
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
    start_agent_with(|_| {}).await
}

/// Issue the certificates, let the test prepare the PKI directory, start the
/// agent on a free port.
async fn start_agent_with(prepare: impl FnOnce(&std::path::Path)) -> Agent {
    let pki = TempDir::new().expect("a temporary PKI directory");
    let ca = CertificateAuthority::init(pki.path()).expect("a new CA");
    ca.issue_node_cert("node-1").expect("a node certificate");
    ca.issue_panel_client_cert("panel")
        .expect("a client certificate");
    prepare(pki.path());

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
    let state_dir = pki.join("state");

    tokio::spawn(async move {
        let output = tokio::process::Command::new(agent_binary())
            .kill_on_drop(true)
            .env("AGENT_BIND", &bind)
            .env("AGENT_PKI_DIR", &pki)
            .env("LEAF_CONFIG", pki.join("config.yml"))
            .env("LEAF_STATE_DIR", state_dir)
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
    let mut request = game_request();
    request.kind = "vm".to_owned();
    let id = gateway
        .create_instance(node, &request)
        .await
        .expect("the mock creates the VM");

    let instance = InstanceRef::new(InstanceKind::Vm, id).expect("a provider id");
    gateway
        .apply_firewall(node, &instance, &target, &rules)
        .await
        .expect("the firewall target crosses the wire");
    gateway
        .remove_firewall(node, &instance)
        .await
        .expect("bypass crosses the wire");

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_wires_configuration_install_logs_and_backup_download() {
    use domain_nodes::gateway::{
        CreateBackupSpec, InstanceAllocation, InstanceConfiguration, InstanceMount,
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
    let instance = InstanceRef::new(InstanceKind::Game, id).expect("a provider id");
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
        .update_instance_config(node, &instance, &configuration)
        .await
        .expect("the configuration is applied");
    gateway
        .run_install_script(node, &instance)
        .await
        .expect("the install script runs");
    let logs = gateway
        .install_logs(node, &instance)
        .await
        .expect("the install logs are returned");
    assert!(logs.contains("install script ran"), "{logs}");
    gateway
        .set_suspended(node, &instance, true)
        .await
        .expect("the suspension reaches the node");

    let archive = gateway
        .create_backup(
            node,
            &instance,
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
        .download_backup(node, &instance, "backup-1", &stored)
        .await
        .expect("the archive downloads");
    assert!(bytes.starts_with(b"mock-backup:"), "{bytes:?}");

    agent.handle.abort();
}

#[tokio::test]
async fn evicting_a_node_drops_its_cached_channel() {
    use domain_nodes::NodeChannelControl;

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

    gateway.evict(node).await;

    assert_eq!(gateway.connected().await, 0);
    gateway.info(node).await.expect("the next call dials again");
    assert_eq!(gateway.connected().await, 1);

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_client_exposes_the_capability_snapshot() {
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

    let mut client = gateway
        .client(node)
        .await
        .expect("the pool dials the agent");
    let snapshot = client
        .get_capabilities(leaf_proto::agent::v1::GetCapabilitiesRequest {})
        .await
        .expect("the agent answers")
        .into_inner();

    assert!(
        snapshot
            .entries
            .iter()
            .any(|entry| entry.scope == "node" && entry.operation == "system_info")
    );

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_maps_the_capability_snapshot_and_checks_instance_kind() {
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

    let capabilities = gateway
        .capabilities(node)
        .await
        .expect("the agent answers with its capabilities");
    assert!(capabilities.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo));

    let id = gateway
        .create_instance(node, &game_request())
        .await
        .expect("the mock creates the game");
    let instance = InstanceRef::new(InstanceKind::Game, id).expect("a provider id");
    let state = gateway
        .instance_state(node, &instance)
        .await
        .expect("the mock owns the game kind and id");
    assert!(matches!(
        state,
        InstanceState::Provisioning
            | InstanceState::Running
            | InstanceState::Stopped
            | InstanceState::Error
            | InstanceState::Deleting
    ));

    let missing =
        InstanceRef::new(InstanceKind::Game, "missing-instance").expect("a valid reference");
    let error = gateway
        .instance_state(node, &missing)
        .await
        .expect_err("the mock does not own the id");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");

    agent.handle.abort();
}

fn agent_public_key(agent: &Agent) -> NodePublicKey {
    let text = std::fs::read_to_string(agent.pki.path().join("node-1-pq.pub"))
        .expect("the agent publishes its PQ public key");
    let bytes = URL_SAFE_NO_PAD
        .decode(text.trim())
        .expect("base64url public key");
    NodePublicKey::from_bytes(&bytes).expect("a valid ML-KEM-768 public key")
}

#[tokio::test]
async fn the_pool_opens_an_envelope_against_the_agent() {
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

    let public_key = agent_public_key(&agent);
    let mut envelope = gateway
        .envelope(node, &public_key)
        .await
        .expect("the envelope opens over the cached connection");

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    envelope
        .send_control(&request)
        .await
        .expect("sends GetCapabilities");
    let ProtocolMessage::Control(response) = envelope
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("capabilities travel as a control message");
    };
    assert_eq!(response.kind(), ControlKind::Capabilities);
    let entries = response.payload()["entries"]
        .as_array()
        .expect("an entries array");
    assert!(
        entries
            .iter()
            .any(|entry| { entry["scope"] == "node" && entry["operation"] == "system_info" })
    );

    let frame = BinaryFrame::new(77, 0, false, b"raw bytes".to_vec()).expect("valid frame");
    envelope
        .send_binary(&frame)
        .await
        .expect("sends a binary frame");
    let ProtocolMessage::Control(refusal) = envelope
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("the refusal is a control message, not an echo of the frame");
    };
    assert_eq!(refusal.kind(), ControlKind::Error);
    let message = refusal.payload()["message"].as_str().expect("a message");
    assert!(message.contains("77"), "{message}");

    let oversized = ControlMessage::new(
        ControlKind::Event,
        json!({ "blob": "x".repeat(MAX_CONTROL_BYTES) }),
    )
    .expect("valid control");
    let error = envelope
        .send_control(&oversized)
        .await
        .expect_err("an oversized control is refused client-side");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert!(
        BinaryFrame::new(1, 0, false, vec![0u8; MAX_FRAME_CHUNK_BYTES + 1]).is_err(),
        "a binary frame above the chunk bound is refused client-side"
    );

    let foreign = NodeStaticKey::generate();
    let foreign_public = foreign.public_key();
    let mut foreign_envelope = gateway
        .envelope(node, &foreign_public)
        .await
        .expect("the stream still opens");
    foreign_envelope
        .send_control(&request)
        .await
        .expect("sends GetCapabilities");
    let outcome = foreign_envelope.recv().await;
    assert!(
        outcome.is_err(),
        "a foreign node key fails envelope authentication"
    );

    agent.handle.abort();
}

fn grant_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn grant_public(key: &SigningKey) -> GrantPublicKey {
    GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
}

fn now_seconds() -> i64 {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the host clock is after the epoch");
    i64::try_from(elapsed.as_secs()).expect("the timestamp fits")
}

fn tunnel_token(key: &SigningKey, issued: i64, expires: i64) -> String {
    GrantClaims::new("leaf-node", "node-1", "tunnel.console", issued, expires)
        .expect("valid claims")
        .single_use()
        .sign(key)
        .expect("signs")
}

async fn open_tunnel(
    envelope: &mut agent_client::EnvelopeClient,
    stream_id: u32,
    token: &str,
) -> TunnelRejectedPayload {
    let open = TunnelOpenPayload::new(stream_id, TunnelKind::Console, token).expect("valid open");
    envelope
        .send_control(
            &ControlMessage::from_payload(ControlKind::TunnelOpen, &open).expect("valid control"),
        )
        .await
        .expect("sends the tunnel open");
    let ProtocolMessage::Control(response) = envelope
        .recv()
        .await
        .expect("a response")
        .expect("a message")
    else {
        panic!("the node answers with a control message");
    };
    assert_eq!(response.kind(), ControlKind::TunnelRejected);
    response
        .payload_as::<TunnelRejectedPayload>()
        .expect("typed rejection")
}

fn pool_for(agent: &Agent) -> (AgentPool, NodeId) {
    let node = NodeId::new();
    let address = agent.address();
    let pool = AgentPool::new(
        material(agent),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    );
    (pool, node)
}

#[tokio::test]
async fn the_pool_verifies_tunnel_capabilities_against_the_configured_grant_key() {
    let key = grant_key();
    let agent = start_agent_with(|dir| {
        std::fs::write(
            dir.join("grant-verifying-key"),
            grant_public(&key).to_string(),
        )
        .expect("writes the grant verifying key");
    })
    .await;
    wait_for(agent.port).await;
    let (pool, node) = pool_for(&agent);
    let public_key = agent_public_key(&agent);
    let mut envelope = pool
        .envelope(node, &public_key)
        .await
        .expect("the envelope opens over the cached connection");
    let now = now_seconds();

    let valid = tunnel_token(&key, now - 60, now + 300);
    let rejection = open_tunnel(&mut envelope, 5, &valid).await;
    assert_eq!(rejection.stream_id(), 5);
    assert_eq!(
        rejection.code(),
        "attachment_unavailable",
        "a valid capability passes verification and stops at the missing attachment"
    );

    let expired = tunnel_token(&key, now - 600, now - 300);
    let rejection = open_tunnel(&mut envelope, 6, &expired).await;
    assert_eq!(rejection.code(), "unauthorized");

    let wrong_node = GrantClaims::new("leaf-node", "node-2", "tunnel.console", now - 60, now + 300)
        .expect("valid claims")
        .single_use()
        .sign(&key)
        .expect("signs");
    let rejection = open_tunnel(&mut envelope, 7, &wrong_node).await;
    assert_eq!(rejection.code(), "unauthorized");

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_tunnel_open_is_refused_without_a_grant_key() {
    let agent = start_agent().await;
    wait_for(agent.port).await;
    let (pool, node) = pool_for(&agent);
    let public_key = agent_public_key(&agent);
    let mut envelope = pool
        .envelope(node, &public_key)
        .await
        .expect("the envelope opens over the cached connection");
    let now = now_seconds();
    let token = tunnel_token(&grant_key(), now - 60, now + 300);

    let rejection = open_tunnel(&mut envelope, 5, &token).await;
    assert_eq!(rejection.code(), "unauthorized");

    agent.handle.abort();
}

#[tokio::test]
async fn the_pool_streams_observed_state_snapshots_and_deltas() {
    let agent = start_agent().await;
    wait_for(agent.port).await;
    let (pool, node) = pool_for(&agent);
    let public_key = agent_public_key(&agent);
    let mut envelope = pool
        .envelope(node, &public_key)
        .await
        .expect("the envelope opens over the cached connection");

    envelope
        .subscribe_observed_state(None, None)
        .await
        .expect("subscribes to observed state");
    let event = envelope
        .recv_observed_state()
        .await
        .expect("an event")
        .expect("a message");
    let agent_client::ObservedStateEvent::Snapshot(snapshot) = event else {
        panic!("the observed-state stream starts with a snapshot");
    };
    assert!(uuid::Uuid::parse_str(snapshot.boot_id()).is_ok());
    assert_eq!(snapshot.revision(), 0);
    assert_ne!(snapshot.state().capabilities().len(), 0);
    assert_eq!(snapshot.state().instances().len(), 0);

    let pulled = envelope
        .pull_state_snapshot()
        .await
        .expect("a pulled snapshot");
    assert_eq!(pulled.boot_id(), snapshot.boot_id());
    assert_eq!(pulled.revision(), 0);

    let boot = snapshot.boot_id().to_owned();
    envelope
        .ack_observed_state(&boot, 0)
        .await
        .expect("acknowledges the current revision");

    let mut reconnected = pool
        .envelope(node, &public_key)
        .await
        .expect("the envelope reopens over the cached connection");
    reconnected
        .subscribe_observed_state(Some(&boot), Some(0))
        .await
        .expect("subscribes with the acknowledged revision");
    let pulled = reconnected
        .pull_state_snapshot()
        .await
        .expect("a pulled snapshot");
    assert_eq!(pulled.boot_id(), boot);
    assert_eq!(pulled.revision(), 0);

    agent.handle.abort();
}

fn desired_configuration(root: &std::path::Path) -> domain_nodes::DesiredNodeConfig {
    use domain_nodes::{
        DataRoot, DataRootPurpose, DesiredNodeConfig, FeaturesConfig, FirewallConfig,
        FirewallToggles, UpnpConfig,
    };

    DesiredNodeConfig::new(
        1,
        vec![
            DataRoot::new("volumes", root, vec![DataRootPurpose::Volumes], None)
                .expect("a valid root"),
        ],
        Vec::new(),
        Vec::new(),
        FirewallConfig::new("eth0", false, FirewallToggles::new(false, false))
            .expect("a valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 0).expect("valid UPnP settings")),
    )
    .expect("a valid desired configuration")
}

#[tokio::test]
async fn the_pool_applies_a_desired_configuration_revision_over_the_envelope() {
    use domain_nodes::{ConfigApplyOutcome, ConfigSubsystemStatuses, NodePqPublicKey};

    let agent = start_agent().await;
    wait_for(agent.port).await;
    let (pool, node) = pool_for(&agent);
    let root = tempfile::TempDir::new().expect("a data root directory");
    let desired = desired_configuration(root.path());
    let public_key = agent_public_key(&agent);
    let verified = NodePqPublicKey::from_bytes(public_key.as_bytes().to_vec()).expect("a key");

    let report = pool
        .apply_config(node, &desired, &verified)
        .await
        .expect("the agent applies the revision");

    assert_eq!(report.outcome(), &ConfigApplyOutcome::Applied);
    assert_eq!(report.applied_revision(), 1);
    assert_eq!(report.digest(), desired.digest());
    assert_eq!(
        report.subsystem_statuses(),
        &ConfigSubsystemStatuses::all_applied()
    );

    agent.handle.abort();
}

#[tokio::test]
async fn apply_config_reports_an_unreachable_agent_as_unavailable() {
    use domain_nodes::NodePqPublicKey;

    let port = free_port().await;
    let node = NodeId::new();
    let address = NodeAddress {
        host: "127.0.0.1".to_owned(),
        port,
        server_name: "node-1".to_owned(),
    };
    let pki = TempDir::new().expect("a temporary PKI directory");
    let ca = CertificateAuthority::init(pki.path()).expect("a new CA");
    ca.issue_panel_client_cert("panel")
        .expect("a panel certificate");
    let pool = AgentPool::new(
        PkiMaterial::load(pki.path()).expect("the panel material"),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    );
    let root = tempfile::TempDir::new().expect("a data root directory");
    let desired = desired_configuration(root.path());
    let public_key = NodeStaticKey::generate().public_key();
    let verified = NodePqPublicKey::from_bytes(public_key.as_bytes().to_vec()).expect("a key");

    let error = pool
        .apply_config(node, &desired, &verified)
        .await
        .expect_err("the unreachable agent fails");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
}
