//! Composition root for the node agent: gRPC over mTLS, health, reflection.
//!
//! The binary owns three things and nothing else: the provider registry, the
//! certificate material, and the listener. Missing certificates are a startup
//! error, never a fallback to plaintext.

mod host;
mod providers;

use std::path::Path;
use std::sync::Arc;

use agent_core::{InstanceFirewallProvider, MockProvider, ProviderRegistry, TransferVerifier};
use agent_grpc::{NodeAgentService, NodeIdentity};
use anyhow::{Context, bail};
use leaf_config::AgentConfig;
use leaf_proto::agent::v1::node_agent_server::NodeAgentServer;
use pki::CertificateAuthority;
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};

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
    let material = CertificateMaterial::load(&config)?;
    let registry = registry_for(&config)?;
    let firewall = firewall_for(&config);
    if config.upnp_enabled {
        let ssdp_bind = config
            .upnp_ssdp_bind
            .parse()
            .context("parsing AGENT_UPNP_SSDP_BIND")?;
        let http_bind = config
            .upnp_http_bind
            .parse()
            .context("parsing AGENT_UPNP_HTTP_BIND")?;
        let gateway = Arc::new(upnp_igd::UpnpGateway::new(
            Arc::clone(&firewall),
            config.upnp_max_ttl_seconds,
        ));
        let location_host = config.upnp_location_host.clone();
        tokio::spawn(async move {
            if let Err(error) = upnp_igd::serve(gateway, ssdp_bind, http_bind, &location_host).await
            {
                tracing::error!(%error, "upnp gateway stopped");
            }
        });
    }
    let service = NodeAgentService::new(
        Arc::new(registry),
        NodeIdentity {
            node_id: config.node_id.clone(),
            software_versions: [("agent".to_owned(), env!("CARGO_PKG_VERSION").to_owned())]
                .into_iter()
                .collect(),
        },
        Arc::new(node_stats),
        Arc::new(host::HostSystem::new(&config, logs)),
    )
    .with_firewall(firewall)
    .with_transfer_verifier(Arc::new(TransferVerifier::system(
        config.signed_url_secret.clone().into_bytes(),
        config.upload_limit_bytes,
    )))
    .with_upload_limit_bytes(config.upload_limit_bytes);

    let (health_reporter, health_service) = tonic_health::server::health_reporter();
    health_reporter
        .set_serving::<NodeAgentServer<NodeAgentService>>()
        .await;

    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(leaf_proto::FILE_DESCRIPTOR_SET)
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .context("building the reflection service")?;

    let tls = ServerTlsConfig::new()
        .identity(material.identity)
        .client_ca_root(material.ca);

    tracing::info!(
        node_id = %config.node_id,
        provider = %config.provider,
        bind = %config.bind,
        "leaf-agent serving"
    );

    Server::builder()
        .tls_config(tls)
        .context("configuring mTLS")?
        .add_service(health_service)
        .add_service(reflection)
        .add_service(NodeAgentServer::new(service))
        .serve(config.bind.parse().context("parsing the bind address")?)
        .await
        .context("serving the agent")?;

    Ok(())
}

/// The certificate material the agent serves with.
struct CertificateMaterial {
    identity: Identity,
    ca: Certificate,
}

impl CertificateMaterial {
    /// Read the CA and this node's certificate from `PKI_DIR`.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing file when the material is absent, so a
    /// node never comes up in plaintext by accident.
    fn load(config: &AgentConfig) -> anyhow::Result<Self> {
        let dir = Path::new(&config.pki_dir);
        let ca_path = dir.join("ca.pem");
        let cert_path = dir.join(format!("{}.pem", config.node_id));
        let key_path = dir.join(format!("{}-key.pem", config.node_id));

        let ca = std::fs::read(&ca_path).with_context(|| missing(&ca_path))?;
        let cert = std::fs::read(&cert_path).with_context(|| missing(&cert_path))?;
        let key = std::fs::read(&key_path).with_context(|| missing(&key_path))?;

        Ok(Self {
            identity: Identity::from_pem(cert, key),
            ca: Certificate::from_pem(ca),
        })
    }
}

fn missing(path: &Path) -> String {
    format!(
        "reading {}; run `just pki-init` then `just agent-issue-cert`",
        path.display()
    )
}

/// The providers this agent serves.
///
/// The mock is the default; `real` is Incus and Wings, wired in `providers`.
/// This function is the only place that knows concrete types.
fn registry_for(config: &AgentConfig) -> anyhow::Result<ProviderRegistry> {
    let mut registry = ProviderRegistry::new();

    match config.provider.as_str() {
        "mock" => {
            registry
                .register_with_capabilities(Arc::new(MockProvider::every_kind()))
                .context("registering the mock provider")?;
        }
        "real" => return providers::registry(config),
        other => bail!("provider `{other}` is unknown; set AGENT_PROVIDER to `mock` or `real`"),
    }

    Ok(registry)
}

/// The node firewall for this agent: deterministic in mock mode, nftables for
/// the real provider.
fn firewall_for(config: &AgentConfig) -> Arc<dyn InstanceFirewallProvider> {
    match config.provider.as_str() {
        "mock" => Arc::new(agent_core::MockInstanceFirewall::default()),
        _ => Arc::new(
            nft_firewall::NftFirewallManager::system(Arc::new(nft_firewall::SystemCommandRunner))
                .with_uplink(config.firewall_uplink.clone())
                .with_state_path(config.firewall_state_path.clone()),
        ),
    }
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
