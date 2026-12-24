//! The panel's console relay against a real `agent-http` server, in process.
//!
//! This is the contract the HTTP E2E suite exercises through the full stack:
//! the panel pushes the desired node configuration, the agent starts its data
//! port from that document, the panel mints a console ticket, and the panel
//! relay opens the console over the data port the node actually listens on.
//! Reproduced here so a regression fails in `just test`, without Docker.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_api::Operation;
use agent_client::{AgentPool, NodeAddress, PkiMaterial};
use agent_core::mock::MockProvider;
use agent_core::ticket::TicketManager;
use agent_core::{NodeDiagnostics, NodeStats, NodeSystemInfo, ProviderRegistry};
use agent_http::{
    ActionServer, ControlTls, NodeE2ee, NodeIdentity, NodeSystemSource, serve_control,
    supervise_data_port,
};
use domain_nodes::gateway::{ConsoleFrame, NodeGateway, NodeGatewayParity};
use domain_nodes::{DataEndpoint, DataTlsMode, Node, NodeConfig, NodeStatus, RelayPolicy};
use leaf_kernel::clock::SystemClock;
use leaf_kernel::id::NodeId;
use pki::CertificateAuthority;
use pq_envelope::{IdentityKeypair, IdentityPublic, SessionCache};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

struct TestSystem;

impl NodeSystemSource for TestSystem {
    fn system_info(&self) -> NodeSystemInfo {
        NodeSystemInfo::default()
    }

    fn addresses(&self) -> Vec<String> {
        Vec::new()
    }

    fn diagnostics(&self) -> NodeDiagnostics {
        NodeDiagnostics::default()
    }
}

fn stats() -> NodeStats {
    NodeStats {
        cpu_percent: 0.0,
        memory_used_mb: 0,
        memory_total_mb: 0,
        disk_used_gb: 0,
        disk_total_gb: 0,
        rx_bytes: 0,
        tx_bytes: 0,
        storage_pools: Vec::new(),
    }
}

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    listener.local_addr().expect("a bound address").port()
}

struct Stack {
    _dir: TempDir,
    server: Arc<ActionServer>,
    control: SocketAddr,
    data_port: u16,
    pki_dir: std::path::PathBuf,
    node_id: NodeId,
    node_identity: IdentityPublic,
}

async fn stack() -> Stack {
    let dir = tempfile::tempdir().expect("a temporary pki directory");
    let ca = CertificateAuthority::init(dir.path()).expect("the test CA");
    ca.issue_panel_client_cert("panel").expect("the panel cert");
    ca.issue_node_cert("localhost").expect("the node cert");
    let panel = pki::PanelIdentity::init(dir.path()).expect("the panel identity");
    let node_identity = IdentityKeypair::generate().expect("the node identity");
    let node_id = NodeId::new();

    let provider = Arc::new(MockProvider::every_kind());
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::clone(&provider))
        .expect("the mock provider registers");

    let data_port = free_port().await;
    let (endpoint_tx, endpoint_rx) = watch::channel(None);
    let server = Arc::new(
        ActionServer::new(
            Arc::new(registry),
            NodeIdentity {
                node_id: node_id.to_string(),
                software_versions: BTreeMap::from([("agent".to_owned(), "test".to_owned())]),
            },
            Arc::new(stats),
            Arc::new(TestSystem),
        )
        .with_container_root(dir.path().join("container-root"))
        .with_wings_config_path(dir.path().join("etc/config.yml"))
        .with_ticket_manager(Arc::new(TicketManager::new(
            "node-secret",
            Arc::new(SystemClock),
        )))
        .with_e2ee(Arc::new(NodeE2ee::new(
            node_id.to_string(),
            Arc::new(node_identity.clone()),
            panel.public(),
            Arc::new(SessionCache::default()),
            Arc::new(SystemClock),
        )))
        .with_data_endpoint_watch(endpoint_tx),
    );
    tokio::spawn(supervise_data_port(
        Arc::clone(&server),
        dir.path().to_path_buf(),
        endpoint_rx,
    ));

    let tls = ControlTls::from_paths(
        &dir.path().join("localhost.pem"),
        &dir.path().join("localhost-key.pem"),
        &dir.path().join("ca.pem"),
    )
    .expect("the control TLS material");
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a control listener");
    let control = listener.local_addr().expect("a bound address");
    let router = server.router();
    tokio::spawn(async move {
        let _ = serve_control(listener, router, tls).await;
    });

    Stack {
        pki_dir: dir.path().to_path_buf(),
        _dir: dir,
        server,
        control,
        data_port,
        node_id,
        node_identity: node_identity.public(),
    }
}

fn node_config(stack: &Stack) -> NodeConfig {
    let base = stack.pki_dir.join("base");
    let mut node = Node::new(
        stack.node_id,
        "node-1".to_owned(),
        "node-1.example.com".to_owned(),
        stack.control.port(),
        "test".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    node.set_base_directory(&base.to_string_lossy())
        .expect("an absolute base directory");
    node.set_data_endpoint(DataEndpoint {
        public_base_url: format!("https://localhost:{}", stack.data_port),
        console_url: None,
        files_url: None,
        listen_address: format!("0.0.0.0:{}", stack.data_port),
        tls: DataTlsMode::Certificate {
            certificate_path: stack
                .pki_dir
                .join("localhost.pem")
                .to_string_lossy()
                .into_owned(),
            key_path: stack
                .pki_dir
                .join("localhost-key.pem")
                .to_string_lossy()
                .into_owned(),
        },
        relay_policy: RelayPolicy::Fallback,
    })
    .expect("a valid data endpoint");
    NodeConfig::from_node(&node)
}

fn pool(stack: &Stack, node: NodeId) -> AgentPool {
    let material = PkiMaterial::load(&stack.pki_dir).expect("the panel material");
    let address = NodeAddress {
        host: "127.0.0.1".to_owned(),
        port: stack.control.port(),
        server_name: "localhost".to_owned(),
        data_base_url: format!("https://localhost:{}", stack.data_port),
        data_listen_address: Some(format!("0.0.0.0:{}", stack.data_port)),
        data_tls_mode: DataTlsMode::Certificate {
            certificate_path: stack
                .pki_dir
                .join("localhost.pem")
                .to_string_lossy()
                .into_owned(),
            key_path: stack
                .pki_dir
                .join("localhost-key.pem")
                .to_string_lossy()
                .into_owned(),
        },
        identity: Some(stack.node_identity.clone()),
    };
    AgentPool::new(
        material,
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    )
}

async fn create_mock_instance(stack: &Stack) -> String {
    let answer = stack
        .server
        .dispatch(&agent_api::ActionRequest::new(
            "instance.create",
            serde_json::json!({
                "server_id": "srv-1",
                "spec": {
                    "kind": "game",
                    "cores": 1,
                    "memory_mb": 512,
                    "disk_gb": 5,
                    "image": "pelican:vanilla",
                },
            }),
        ))
        .await;
    let data = answer.into_result().expect("an operation handle");
    let id = serde_json::from_value::<agent_api::OperationHandle>(data)
        .expect("a handle")
        .operation_id;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let answer = stack
                .server
                .dispatch(&agent_api::ActionRequest::new(
                    "node.operation",
                    serde_json::json!({ "operation_id": id }),
                ))
                .await;
            if let Ok(data) = answer.into_result() {
                let operation: Operation = serde_json::from_value(data).expect("an operation");
                if let Some(agent_api::OperationOutcome::Succeeded { data }) = operation.outcome {
                    return data["provider_id"]
                        .as_str()
                        .expect("a provider id")
                        .to_owned();
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the create finishes")
}

#[tokio::test]
async fn the_panel_relays_a_console_echo_through_the_configured_data_port() {
    let stack = stack().await;
    let node_id = stack.node_id;
    let config = node_config(&stack);
    let pool = pool(&stack, node_id);

    pool.update_config(node_id, &config)
        .await
        .expect("the node configuration push applies");

    let provider_id = create_mock_instance(&stack).await;

    let ticket = pool
        .console_ticket(node_id, &provider_id, false)
        .await
        .expect("the agent mints a console ticket");
    assert!(
        ticket
            .url
            .starts_with(&format!("wss://localhost:{}", stack.data_port)),
        "the ticket points at the configured public URL: {}",
        ticket.url
    );

    let (input_tx, input_rx) = mpsc::unbounded_channel();
    let (output_tx, mut output_rx) = mpsc::unbounded_channel();
    let relay = tokio::spawn({
        let pool = Arc::new(pool);
        let provider_id = provider_id.clone();
        async move {
            pool.open_console(node_id, &provider_id, input_rx, output_tx)
                .await
        }
    });

    input_tx
        .send(ConsoleFrame::Input(b"hello from the panel".to_vec()))
        .expect("the frame is queued");
    let echoed = tokio::time::timeout(Duration::from_secs(5), output_rx.recv())
        .await
        .expect("the echo arrives");
    let Some(ConsoleFrame::Output(bytes)) = echoed else {
        panic!(
            "the relay ended without output: {:?}",
            tokio::time::timeout(Duration::from_secs(5), relay)
                .await
                .expect("the relay task finishes")
        );
    };
    assert_eq!(bytes, b"hello from the panel");
    drop(input_tx);
    let _ = tokio::time::timeout(Duration::from_secs(5), relay).await;
}
