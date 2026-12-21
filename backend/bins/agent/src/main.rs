//! Composition root for the node agent: gRPC over mTLS, health, reflection.
//!
//! The binary owns three things and nothing else: the provider registry, the
//! certificate material, and the listener. Missing certificates are a startup
//! error, never a fallback to plaintext.

mod config_apply;
mod host;
mod providers;
mod vnc;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::observed_state::{
    AppliedConfigState, AppliedConfigStatus, BootId, FirewallEnforcement, NodeHealth,
    ObservedDataRoot, ObservedState, ObservedStateTracker,
};
use agent_core::{
    CapabilityOperation, CapabilityScope, CapabilityState, InstanceFirewallProvider, MockProvider,
    NodeRuntime, ProviderRegistry,
};
use agent_grpc::{NodeAgentService, NodeIdentity};
use anyhow::{Context, bail};
use leaf_config::AgentConfig;
use leaf_kernel::grants::GrantPublicKey;
use leaf_proto::agent::v1::node_agent_server::NodeAgentServer;
use node_config::{BootstrapConfig, ConfigHandle, NodeConfigStore, ProviderEndpoints};
use node_transport::TlsMaterial;
use pki::{CertificateAuthority, NodePqKey};
use tokio::net::TcpListener;
use tonic::service::Routes;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let logs = leaf_telemetry::init_capturing(500);

    // tonic's TLS stack leaves the crypto provider to the process; the panel and
    // the agent both use ring, so the choice is made here, before any listener.
    // Already installed is fine: another component may have done it first.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let config = AgentConfig::load().context("loading the agent config")?;

    match std::env::args().nth(1).as_deref() {
        Some("--pki-init") => return init_ca(&config),
        Some("--issue-node-cert") => return issue_node_cert(&config),
        Some("--mock") | None => {}
        Some(other) => {
            bail!("unknown option `{other}`; try `--mock`, `--pki-init` or `--issue-node-cert`");
        }
    }

    serve(config, logs).await
}

fn init_ca(config: &AgentConfig) -> anyhow::Result<()> {
    let ca = CertificateAuthority::init(&config.pki_dir)
        .with_context(|| format!("creating the CA in {}", config.pki_dir))?;
    ca.issue_panel_client_cert("panel")
        .context("issuing the panel client certificate")?;

    println!("certificate authority ready in {}", config.pki_dir);
    Ok(())
}

fn issue_node_cert(config: &AgentConfig) -> anyhow::Result<()> {
    let ca = CertificateAuthority::load(&config.pki_dir)
        .with_context(|| format!("loading the CA from {}", config.pki_dir))?;
    let issued = ca
        .issue_node_cert(&config.node_id)
        .context("issuing this node's certificate")?;

    println!("{}", issued.cert_path.display());
    Ok(())
}

async fn serve(config: AgentConfig, logs: Arc<leaf_telemetry::LogBuffer>) -> anyhow::Result<()> {
    let (store, config_handle) = load_node_config(&config)?;
    let config_apply = config_apply::config_engine(Arc::clone(&store), config_handle.clone());
    tracing::info!(
        path = %store.path().display(),
        applied_revision = config_handle.revision(),
        "node configuration loaded"
    );
    let material =
        TlsMaterial::load(Path::new(&config.pki_dir), &config.node_id).with_context(|| {
            format!(
                "loading the TLS material from {}; run `just pki-init` then `just agent-issue-cert`",
                config.pki_dir
            )
        })?;
    let pq_key = NodePqKey::load_or_generate(&config.pki_dir, &config.node_id)
        .with_context(|| format!("loading the node PQ key from {}", config.pki_dir))?;
    let state_dir = state_dir_from_agent(&config);
    std::fs::create_dir_all(&state_dir)
        .with_context(|| format!("creating the node state directory {}", state_dir.display()))?;
    let operations_path = state_dir.join("operations.json");
    let outbox_path = state_dir.join("shim-events.jsonl");
    let events = Arc::new(
        agent_core::NodeEventHub::open(&outbox_path, agent_core::DEFAULT_OUTBOX_CAPACITY)
            .with_context(|| {
                format!("opening the node event outbox at {}", outbox_path.display())
            })?,
    );
    let sink: Arc<dyn agent_core::ShimEventSink> = events.clone();
    let registry = Arc::new(registry_for(&config, &config_handle, sink)?);
    let firewall = firewall_for(&config, &config_handle);
    let runtime =
        Arc::new(NodeRuntime::new(Arc::clone(&registry)).with_firewall(Arc::clone(&firewall)));
    let identity = NodeIdentity {
        node_id: config.node_id.clone(),
        software_versions: [("agent".to_owned(), env!("CARGO_PKG_VERSION").to_owned())]
            .into_iter()
            .collect(),
    };
    let observed = observed_state_tracker(&runtime, &config_handle, &identity)?;
    spawn_upnp(&config, &config_handle, &firewall)?;
    let session_control = Arc::new(agent_core::SessionControlHub::new());
    let service = NodeAgentService::new(
        registry,
        identity,
        Arc::new(node_stats),
        Arc::new(host::HostSystem::new(&config, logs)),
    )
    .with_runtime(runtime)
    .with_event_hub(Arc::clone(&events))
    .with_file_tunnel_attachment()
    .with_transfer_tunnel_attachment()
    .with_upload_limit_bytes(config.upload_limit_bytes)
    .with_pq_key(pq_key.into_key())
    .with_operation_store_path(&operations_path)
    .context("opening the operation store")?
    .with_observed_state(Arc::new(observed))
    .with_config_apply(config_apply)
    .with_session_control(Arc::clone(&session_control));
    let mut service = configure_tunnels(service, &config.pki_dir)?;
    if let Some(port) = vnc_port(&config.vnc_bind) {
        service = service.with_vnc_endpoint(config.vnc_endpoint_host.clone(), port);
    }
    spawn_vnc_endpoint(&config, session_control)?;

    let (health_reporter, health_service) = tonic_health::server::health_reporter();
    health_reporter
        .set_serving::<NodeAgentServer<NodeAgentService>>()
        .await;

    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(leaf_proto::FILE_DESCRIPTOR_SET)
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .context("building the reflection service")?;

    let tls = node_transport::server_config(&material).context("building the node TLS profile")?;
    let routes = Routes::new(health_service)
        .add_service(reflection)
        .add_service(NodeAgentServer::new(service));
    let listener = TcpListener::bind(&config.bind)
        .await
        .with_context(|| format!("binding {}", config.bind))?;

    tracing::info!(
        node_id = %config.node_id,
        provider = %config.provider,
        bind = %config.bind,
        "leaf-agent serving"
    );

    node_transport::serve_routes(listener, tls, routes)
        .await
        .context("serving the agent")?;

    Ok(())
}

fn vnc_port(bind: &str) -> Option<u16> {
    bind.rsplit_once(':')
        .and_then(|(_, port)| port.parse::<u16>().ok())
}

fn spawn_vnc_endpoint(
    config: &AgentConfig,
    session_control: Arc<agent_core::SessionControlHub>,
) -> anyhow::Result<()> {
    let Some(grant_key) = load_grant_key(&config.pki_dir)? else {
        tracing::warn!(
            pki_dir = %config.pki_dir,
            "no grant verifying key; the VNC endpoint is disabled"
        );
        return Ok(());
    };
    let tls = vnc::server_config(Path::new(&config.pki_dir), &config.node_id)
        .context("building the VNC endpoint TLS profile")?;
    let gate = vnc::build_gate(
        &config.node_id,
        grant_key,
        Arc::clone(&session_control),
        agent_core::DirectSessionLimits::default(),
    )
    .context("building the VNC session gate")?;
    let vnc_config = config.clone();
    tokio::spawn(async move {
        if let Err(error) = vnc::serve(&vnc_config, tls, gate, session_control).await {
            tracing::error!(%error, "the VNC endpoint stopped");
        }
    });
    Ok(())
}

/// Start the `UPnP` responder when the node or desired configuration enables
/// it.
fn spawn_upnp(
    config: &AgentConfig,
    config_handle: &ConfigHandle,
    firewall: &Arc<dyn InstanceFirewallProvider>,
) -> anyhow::Result<()> {
    let desired_upnp_enabled = config_handle
        .current()
        .desired()
        .is_some_and(|desired| desired.features().upnp().enabled());
    if !config.upnp_enabled && !desired_upnp_enabled {
        return Ok(());
    }
    let ssdp_bind = config
        .upnp_ssdp_bind
        .parse()
        .context("parsing AGENT_UPNP_SSDP_BIND")?;
    let http_bind = config
        .upnp_http_bind
        .parse()
        .context("parsing AGENT_UPNP_HTTP_BIND")?;
    let gateway = Arc::new(
        upnp_igd::UpnpGateway::new(Arc::clone(firewall), config.upnp_max_ttl_seconds)
            .with_config(config_handle.clone()),
    );
    let location_host = config.upnp_location_host.clone();
    tokio::spawn(async move {
        if let Err(error) = upnp_igd::serve(gateway, ssdp_bind, http_bind, &location_host).await {
            tracing::error!(%error, "upnp gateway stopped");
        }
    });
    Ok(())
}

/// Verify tunnel capabilities with the panel's public grant key when the PKI
/// directory carries one; otherwise tunnel opens stay refused.
fn configure_tunnels(service: NodeAgentService, pki_dir: &str) -> anyhow::Result<NodeAgentService> {
    let Some(key) = load_grant_key(pki_dir)? else {
        tracing::warn!(
            pki_dir = %pki_dir,
            "no grant verifying key; tunnel streams are unavailable"
        );
        return Ok(service);
    };
    service
        .with_grant_public_key(key)
        .context("configuring the grant verifying key")
}

/// Load the panel's public grant key from the PKI directory, when present.
///
/// The node verifies tunnel capabilities with public material only; without
/// the key every tunnel open is refused.
fn load_grant_key(pki_dir: &str) -> anyhow::Result<Option<GrantPublicKey>> {
    let path = Path::new(pki_dir).join("grant-verifying-key");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let key = text
        .trim()
        .parse::<GrantPublicKey>()
        .with_context(|| format!("parsing {}", path.display()))?;
    Ok(Some(key))
}

/// The providers this agent serves.
///
/// The mock is the default; `real` is Incus and Wings, wired in `providers`.
/// This function is the only place that knows concrete types.
fn registry_for(
    config: &AgentConfig,
    config_handle: &ConfigHandle,
    events: Arc<dyn agent_core::ShimEventSink>,
) -> anyhow::Result<ProviderRegistry> {
    let mut registry = ProviderRegistry::new();

    match config.provider.as_str() {
        "mock" => {
            let provider = MockProvider::every_kind();
            let declaration = provider.declaration();
            registry
                .register_declared(Arc::new(provider), declaration)
                .context("registering the mock provider")?;
        }
        "real" => return providers::registry(config, config_handle, events),
        other => bail!("provider `{other}` is unknown; set AGENT_PROVIDER to `mock` or `real`"),
    }

    Ok(registry)
}

/// The node firewall for this agent: deterministic in mock mode, nftables for
/// the real provider.
fn firewall_for(
    config: &AgentConfig,
    config_handle: &ConfigHandle,
) -> Arc<dyn InstanceFirewallProvider> {
    if config.provider.as_str() == "mock" {
        Arc::new(agent_core::MockInstanceFirewall::default())
    } else {
        let state_path = config_handle
            .current()
            .bootstrap()
            .providers()
            .firewall_state_path()
            .to_path_buf();
        Arc::new(
            nft_firewall::NftFirewallManager::system(Arc::new(nft_firewall::SystemCommandRunner))
                .with_uplink(config.firewall_uplink.clone())
                .with_config(config_handle.clone())
                .with_state_path(state_path),
        )
    }
}

/// The observed-state tracker the agent streams from.
///
/// The snapshot starts from the runtime's capabilities, the current data-root
/// probes, the firewall capability, and the applied configuration revision.
fn observed_state_tracker(
    runtime: &NodeRuntime,
    config_handle: &ConfigHandle,
    identity: &NodeIdentity,
) -> anyhow::Result<ObservedStateTracker> {
    let boot_id = BootId::generate();
    let capabilities = runtime.capabilities();
    let firewall = match capabilities.get(CapabilityScope::Node, CapabilityOperation::Firewall) {
        Some(CapabilityState::Ready) => FirewallEnforcement::Enforced,
        Some(CapabilityState::Unavailable { reason }) if !reason.trim().is_empty() => {
            FirewallEnforcement::Unavailable {
                reason: reason.clone(),
            }
        }
        _ => FirewallEnforcement::Unavailable {
            reason: "firewall enforcement is unavailable".to_owned(),
        },
    };
    let data_roots = node_config::probe_roots(config_handle)
        .into_iter()
        .map(|root| {
            ObservedDataRoot::new(
                root.name(),
                root.available(),
                root.writable(),
                root.capacity_bytes(),
                root.free_bytes(),
                root.reason().map(str::to_owned),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let snapshot = config_handle.current();
    let applied_config = if snapshot.applied_revision() == 0 && snapshot.applied_digest().is_empty()
    {
        None
    } else {
        Some(AppliedConfigState::new(
            snapshot.applied_revision(),
            snapshot.applied_digest(),
            AppliedConfigStatus::Applied,
        )?)
    };
    let state = ObservedState::new(
        boot_id.clone(),
        NodeHealth::Healthy,
        identity.software_versions.clone(),
        capabilities,
        data_roots,
        firewall,
        applied_config,
        Vec::new(),
    )?;
    Ok(ObservedStateTracker::new(boot_id, state))
}

/// Loads the node-local configuration file and builds the shared snapshot
/// handle consumers read.
///
/// The store is the persistence owner for the configuration-apply RPC. Until
/// that RPC and the subsystem appliers are wired, the loaded snapshot is
/// published unchanged; a later task publishes new revisions through the same
/// handle.
fn load_node_config(config: &AgentConfig) -> anyhow::Result<(Arc<NodeConfigStore>, ConfigHandle)> {
    let path = std::env::var("LEAF_CONFIG")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from("/etc/leaf/config.yml"), PathBuf::from);
    let bootstrap = bootstrap_from_agent(config)?;
    let store = NodeConfigStore::open_or_init(&path, bootstrap)
        .with_context(|| format!("loading the node configuration from {}", path.display()))?;
    let handle = ConfigHandle::new(store.snapshot());
    Ok((Arc::new(store), handle))
}

/// Builds a bootstrap section from the existing `AGENT_*` environment when the
/// configuration file is absent.
fn bootstrap_from_agent(config: &AgentConfig) -> anyhow::Result<BootstrapConfig> {
    let endpoints = ProviderEndpoints::new(
        incus_socket_path(),
        config.wings_url.clone(),
        config.shim_bind.clone(),
        config.firewall_state_path.clone(),
    )
    .map_err(|errors| anyhow::anyhow!("invalid provider endpoints from environment: {errors:?}"))?;
    BootstrapConfig::new(
        config.node_id.clone(),
        config.bind.clone(),
        config.pki_dir.clone(),
        state_dir_from_agent(config),
        config.panel_url.clone(),
        "env:AGENT_CREDENTIAL",
        endpoints,
    )
    .map_err(|errors| {
        anyhow::anyhow!("invalid bootstrap configuration from environment: {errors:?}")
    })
}

/// The Incus socket the existing environment points at, matching the
/// `incus-client` resolution order.
fn incus_socket_path() -> PathBuf {
    if let Ok(socket) = std::env::var("INCUS_SOCKET")
        && !socket.trim().is_empty()
    {
        return PathBuf::from(socket);
    }
    if let Ok(directory) = std::env::var("INCUS_DIR")
        && !directory.trim().is_empty()
    {
        return PathBuf::from(directory).join("unix.socket");
    }
    let run = PathBuf::from("/run/incus/unix.socket");
    if run.exists() {
        run
    } else {
        PathBuf::from("/var/lib/incus/unix.socket")
    }
}

/// The state directory implied by the existing environment.
fn state_dir_from_agent(config: &AgentConfig) -> PathBuf {
    if let Ok(directory) = std::env::var("LEAF_STATE_DIR")
        && !directory.trim().is_empty()
    {
        return PathBuf::from(directory);
    }
    Path::new(&config.firewall_state_path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("/var/lib/leaf"), Path::to_path_buf)
}

/// A node-level reading, from the host's own `/proc`.
fn node_stats() -> agent_core::NodeStats {
    let memory_total_mb = read_meminfo("MemTotal").unwrap_or(0);
    let memory_used_mb = memory_total_mb.saturating_sub(read_meminfo("MemAvailable").unwrap_or(0));
    let (rx_bytes, tx_bytes) = read_network_bytes().unwrap_or_default();

    agent_core::NodeStats {
        cpu_percent: read_cpu_percent().unwrap_or_default(),
        memory_used_mb,
        memory_total_mb,
        disk_used_gb: 0,
        disk_total_gb: 0,
        rx_bytes,
        tx_bytes,
        storage_pools: Vec::new(),
    }
}

/// Total bytes received and transmitted across the host's interfaces.
fn read_network_bytes() -> Option<(u64, u64)> {
    let contents = std::fs::read_to_string("/proc/net/dev").ok()?;
    let mut rx_bytes = 0u64;
    let mut tx_bytes = 0u64;
    for line in contents.lines().skip(2) {
        let Some((_, counters)) = line.split_once(':') else {
            continue;
        };
        let fields: Vec<&str> = counters.split_whitespace().collect();
        let Some(rx) = fields.first().and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        let Some(tx) = fields.get(8).and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        rx_bytes = rx_bytes.saturating_add(rx);
        tx_bytes = tx_bytes.saturating_add(tx);
    }

    Some((rx_bytes, tx_bytes))
}

/// One `MemTotal`-style field from `/proc/meminfo`, in megabytes.
fn read_meminfo(field: &str) -> Option<u64> {
    let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = contents.lines().find(|line| line.starts_with(field))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;

    Some(kilobytes / 1024)
}

/// The one-minute load average, as a percentage of the node's cores.
fn read_cpu_percent() -> Option<f64> {
    let contents = std::fs::read_to_string("/proc/loadavg").ok()?;
    let load: f64 = contents.split_whitespace().next()?.parse().ok()?;
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

    Some(load / f64::from(u32::try_from(cores).unwrap_or(1)) * 100.0)
}
