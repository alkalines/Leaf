//! Composition root for the node agent: the HTTP action server over mTLS.
//!
//! The binary owns the provider registry, the certificate material, and the
//! listener. Missing certificates are a startup error, never a fallback to
//! plaintext.

mod host;
mod providers;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::status::StatusProvider;
use agent_core::{
    MockInstanceFirewall, MockProvider, MockStatusProvider, ProviderRegistry, TicketManager,
};
use agent_http::{
    ActionServer, ControlTls, NodeIdentity, WingsCredentials, serve_control_with_shutdown,
};
use anyhow::{Context, bail};
use leaf_config::AgentConfig;
use leaf_kernel::clock::SystemClock;
use leaf_telemetry::LogBuffer;
use pki::CertificateAuthority;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Run the agent from its environment configuration.
///
/// # Errors
///
/// Returns an error when the configuration, certificate material, or listener
/// cannot be prepared.
pub fn run() -> anyhow::Result<()> {
    let logs = leaf_telemetry::init_capturing(500);
    agent_http::tls::install_crypto_provider();

    let config = AgentConfig::load().context("loading the agent config")?;

    match std::env::args().nth(1).as_deref() {
        Some("--pki-init") => return init_ca(&config),
        Some("--issue-node-cert") => return issue_node_cert(&config),
        Some("--mock") | None => {}
        Some(other) => {
            bail!("unknown option `{other}`; try `--mock`, `--pki-init` or `--issue-node-cert`");
        }
    }

    let runtime = tokio::runtime::Runtime::new().context("starting the tokio runtime")?;
    runtime.block_on(serve(config, logs))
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

async fn serve(config: AgentConfig, logs: Arc<LogBuffer>) -> anyhow::Result<()> {
    let running = start_agent(config, logs).await?;
    wait_for_shutdown_signal().await;
    running.shutdown().await
}

/// A running mock or real agent whose listener can be stopped from a test.
pub struct RunningAgent {
    /// The address the control listener is bound to.
    pub addr: std::net::SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    join: JoinHandle<anyhow::Result<()>>,
    wings_shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    wings_join: Option<JoinHandle<Result<(), leaf_kernel::error::DomainError>>>,
    data_join: Option<JoinHandle<()>>,
}

impl RunningAgent {
    /// Stop the control listener and Wings, waiting for both to finish.
    ///
    /// # Errors
    ///
    /// Returns the listener's or Wings supervisor's failure, when it had one.
    pub async fn shutdown(mut self) -> anyhow::Result<()> {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        self.join.await.context("joining the control server")??;
        if let Some(shutdown) = self.wings_shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(join) = self.wings_join.take() {
            join.await
                .context("joining the Wings supervisor")?
                .map_err(|error| anyhow::anyhow!("{error}"))?;
        }
        if let Some(join) = self.data_join.take() {
            join.abort();
        }
        Ok(())
    }
}

/// Start the agent's control listener from `config`.
///
/// # Errors
///
/// Returns an error when the certificate material, providers, or listener
/// cannot be prepared.
#[expect(
    clippy::too_many_lines,
    reason = "the agent composition root wires every provider and listener in one place"
)]
pub async fn start_agent(
    config: AgentConfig,
    logs: Arc<LogBuffer>,
) -> anyhow::Result<RunningAgent> {
    let tls = ControlTls::from_paths(
        &Path::new(&config.pki_dir).join(format!("{}.pem", config.node_id)),
        &Path::new(&config.pki_dir).join(format!("{}-key.pem", config.node_id)),
        &Path::new(&config.pki_dir).join("ca.pem"),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
    .with_context(|| {
        format!(
            "reading the node certificate material from {}",
            config.pki_dir
        )
    })?;

    let (registry, status_providers, reconciler, game_ports) = match config.provider.as_str() {
        "mock" => {
            let mut registry = ProviderRegistry::new();
            registry
                .register_with_capabilities(Arc::new(MockProvider::every_kind()))
                .context("registering the mock provider")?;
            let status: Vec<Arc<dyn StatusProvider>> = vec![Arc::new(MockStatusProvider::new())];
            (registry, status, None, None)
        }
        "real" => {
            let real = providers::registry(&config)?;
            (
                real.registry,
                real.status_providers,
                real.reconciler,
                real.game_ports,
            )
        }
        other => bail!("provider `{other}` is unknown; set AGENT_PROVIDER to `mock` or `real`"),
    };
    let registry = Arc::new(registry);

    let firewall = firewall_for(&config);
    if config.upnp_enabled {
        spawn_upnp(&config, Arc::clone(&firewall))?;
    }

    let secret = node_secret(&config);
    let tickets = Arc::new(TicketManager::new(secret, Arc::new(SystemClock)));
    let wings_config_path = std::env::var("AGENT_WINGS_CONFIG_PATH")
        .map_or_else(|_| PathBuf::from("/etc/pelican/config.yml"), PathBuf::from);
    let wings_credentials = WingsCredentials {
        token_id: config.wings_token_id.clone(),
        token: config.wings_token.clone(),
        shim_url: format!("http://{}", config.shim_bind),
    };
    let (wings_updates_tx, wings_updates_rx) = tokio::sync::watch::channel(String::new());
    let (data_endpoint_tx, data_endpoint_rx) = tokio::sync::watch::channel(None);
    let (wings_shutdown, wings_join) = if config.provider == "real" {
        let program =
            std::env::var("AGENT_WINGS_BIN").unwrap_or_else(|_| "/usr/local/bin/wings".to_owned());
        let supervisor = agent_http::wings::WingsSupervisor::new(
            Arc::new(agent_http::wings::CommandChildProcess::new(program)),
            wings_config_path.clone(),
            wings_updates_rx,
        );
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        let join = tokio::spawn(async move {
            supervisor
                .run(async move {
                    let _ = shutdown_rx.await;
                })
                .await
        });
        (Some(shutdown_tx), Some(join))
    } else {
        (None, None)
    };

    let mut server = ActionServer::new(
        registry,
        NodeIdentity {
            node_id: config.node_id.clone(),
            software_versions: BTreeMap::from([(
                "agent".to_owned(),
                env!("CARGO_PKG_VERSION").to_owned(),
            )]),
        },
        Arc::new(node_stats),
        Arc::new(host::HostSystem::new(&config, logs)),
    )
    .with_firewall(firewall)
    .with_transfer_verifier(Arc::new(agent_core::TransferVerifier::system(
        config.signed_url_secret.clone().into_bytes(),
        config.upload_limit_bytes,
    )))
    .with_upload_limit_bytes(config.upload_limit_bytes)
    .with_ticket_manager(tickets)
    .with_wings_config_path(wings_config_path)
    .with_wings_credentials(wings_credentials)
    .with_wings_updates(wings_updates_tx)
    .with_data_endpoint_watch(data_endpoint_tx);
    for provider in status_providers {
        server = server.with_status_provider(provider);
    }
    if let Some(reconciler) = reconciler {
        server = server.with_reconciler(reconciler);
    }
    if let Some(game_ports) = game_ports {
        server = server.with_game_ports(game_ports);
    }
    let server = Arc::new(server);
    let data_join = Some(tokio::spawn(agent_http::supervise_data_port(
        Arc::clone(&server),
        PathBuf::from(&config.pki_dir),
        data_endpoint_rx,
    )));
    let router = server.router();

    let listener = TcpListener::bind(&config.bind)
        .await
        .with_context(|| format!("binding {}", config.bind))?;
    let addr = listener.local_addr().context("reading the bound address")?;

    tracing::info!(
        node_id = %config.node_id,
        provider = %config.provider,
        bind = %addr,
        "leaf-agent serving"
    );

    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let join = tokio::spawn(async move {
        serve_control_with_shutdown(listener, router, tls, async move {
            let _ = shutdown_rx.await;
        })
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))
    });

    Ok(RunningAgent {
        addr,
        shutdown: Some(shutdown_tx),
        join,
        wings_shutdown,
        wings_join,
        data_join,
    })
}

fn spawn_upnp(
    config: &AgentConfig,
    firewall: Arc<dyn agent_core::InstanceFirewallProvider>,
) -> anyhow::Result<()> {
    let ssdp_bind = config
        .upnp_ssdp_bind
        .parse()
        .context("parsing AGENT_UPNP_SSDP_BIND")?;
    let http_bind = config
        .upnp_http_bind
        .parse()
        .context("parsing AGENT_UPNP_HTTP_BIND")?;
    let gateway = Arc::new(upnp_igd::UpnpGateway::new(
        firewall,
        config.upnp_max_ttl_seconds,
    ));
    let location_host = config.upnp_location_host.clone();
    tokio::spawn(async move {
        if let Err(error) = upnp_igd::serve(gateway, ssdp_bind, http_bind, &location_host).await {
            tracing::error!(%error, "upnp gateway stopped");
        }
    });
    Ok(())
}

fn node_secret(config: &AgentConfig) -> Vec<u8> {
    let key_path = Path::new(&config.pki_dir).join(format!("{}-key.pem", config.node_id));
    std::fs::read(key_path).unwrap_or_else(|_| config.signed_url_secret.clone().into_bytes())
}

/// The node firewall for this agent: deterministic in mock mode, nftables for
/// the real provider.
fn firewall_for(config: &AgentConfig) -> Arc<dyn agent_core::InstanceFirewallProvider> {
    match config.provider.as_str() {
        "mock" => Arc::new(MockInstanceFirewall::default()),
        _ => Arc::new(
            nft_firewall::NftFirewallManager::system(Arc::new(nft_firewall::SystemCommandRunner))
                .with_uplink(config.firewall_uplink.clone())
                .with_state_path(config.firewall_state_path.clone()),
        ),
    }
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = ctrl_c.await;
            return;
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = ctrl_c.await;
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
