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

use agent_api::{
    DataEndpoint as ApiDataEndpoint, DataTlsMode as ApiDataTlsMode, NodeConfig as ApiNodeConfig,
    RelayPolicy as ApiRelayPolicy, StorageLocation as ApiStorageLocation, WingsConfig,
};
use agent_core::status::StatusProvider;
use agent_core::{
    MockInstanceFirewall, MockProvider, MockStatusProvider, NodeE2eeClient, ProviderRegistry,
    TicketManager,
};
use agent_http::{
    ActionServer, ControlTls, NodeE2ee, NodeIdentity, WingsCredentials, serve_control_with_shutdown,
};
use anyhow::{Context, bail};
use leaf_config::AgentConfig;
use leaf_kernel::clock::SystemClock;
use leaf_telemetry::LogBuffer;
use pq_envelope::{IdentityKeypair, IdentityPublic, NodeBinding, SealedBootstrap, SessionCache};
use serde_json::{Value, json};
use std::time::Duration;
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
        Some("--mock") | None => {}
        Some(other) => {
            bail!("unknown option `{other}`; try `--mock` or no option");
        }
    }

    let runtime = tokio::runtime::Runtime::new().context("starting the tokio runtime")?;
    runtime.block_on(serve(config, logs))
}

async fn serve(config: AgentConfig, logs: Arc<LogBuffer>) -> anyhow::Result<()> {
    let running = start_agent(config, logs).await?;
    wait_for_shutdown_signal().await;
    running.shutdown().await
}

const NODE_CERT_FILE: &str = "node.pem";
const NODE_KEY_FILE: &str = "node-key.pem";
const CA_FILE: &str = "ca.pem";
const IDENTITY_FILE: &str = "identity.json";
const BINDING_FILE: &str = "node-binding.json";
const ENROLL_REQUEST_PURPOSE: &str = "enroll-request";
const ENROLL_RESPONSE_PURPOSE: &str = "enroll-response";

#[derive(Debug, serde::Deserialize)]
struct EnrollmentResponse {
    sealed: SealedBootstrap,
}

#[derive(Debug, serde::Deserialize)]
struct EnrollmentPayload {
    certificate_pem: String,
    ca_pem: String,
    binding: NodeBinding,
}

fn ensure_node_identity(config: &AgentConfig) -> anyhow::Result<IdentityKeypair> {
    let pki = Path::new(&config.pki_dir);
    let path = pki.join(IDENTITY_FILE);
    if path.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .with_context(|| format!("reading {}", path.display()))?
                .permissions()
                .mode()
                & 0o777;
            if mode & 0o077 != 0 {
                bail!("{} has permissions {mode:o}; expected 0600", path.display());
            }
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        return IdentityKeypair::from_secret(&text)
            .context("decoding the node identity private key");
    }
    std::fs::create_dir_all(pki).with_context(|| format!("creating {}", pki.display()))?;
    let identity = IdentityKeypair::generate().context("generating the node identity")?;
    let secret = identity
        .encode_secret()
        .context("encoding the node identity")?;
    write_private(&path, &secret)?;
    Ok(identity)
}

async fn ensure_node_certificate(
    config: &AgentConfig,
) -> anyhow::Result<(IdentityKeypair, NodeBinding)> {
    let panel_identity = config
        .panel_identity
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("node config is missing panel_identity"))?;
    let identity = ensure_node_identity(config)?;
    let pki = Path::new(&config.pki_dir);
    let cert_path = pki.join(NODE_CERT_FILE);
    let key_path = pki.join(NODE_KEY_FILE);
    let ca_path = pki.join(CA_FILE);
    let binding_path = pki.join(BINDING_FILE);
    if cert_path.exists() && key_path.exists() && ca_path.exists() && binding_path.exists() {
        let text = std::fs::read_to_string(&binding_path)
            .with_context(|| format!("reading {}", binding_path.display()))?;
        let binding: NodeBinding =
            serde_json::from_str(&text).context("decoding the node identity binding")?;
        verify_binding(panel_identity, &binding, &config.node_id, &identity)?;
        return Ok((identity, binding));
    }
    if config.node_id.trim().is_empty()
        || config.token_id.trim().is_empty()
        || config.token.trim().is_empty()
    {
        bail!("node config is missing uuid, token_id, or token");
    }
    if config.ca_certificate.trim().is_empty() {
        bail!("node config is missing ca_certificate");
    }
    std::fs::create_dir_all(pki).with_context(|| format!("creating {}", pki.display()))?;

    let generated = pki::generate_csr(&config.node_id).context("generating the node CSR")?;
    let request = json!({
        "token": config.bearer(),
        "csr_pem": generated.csr_pem,
        "identity": identity.public(),
    });
    let request_bytes = serde_json::to_vec(&request).context("encoding the enrollment request")?;
    let sealed_request =
        pq_envelope::seal_bootstrap(panel_identity.kem(), ENROLL_REQUEST_PURPOSE, &request_bytes)
            .context("sealing the enrollment request")?;
    let client = panel_client(config)?;
    let url = format!(
        "{}/api/v1/nodes/{}/enroll",
        config.panel_url.trim_end_matches('/'),
        config.node_id
    );
    let response = client
        .post(&url)
        .json(&json!({ "sealed": sealed_request }))
        .send()
        .await
        .with_context(|| format!("enrolling with the panel at {url}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        bail!("the panel refused node enrollment with {status}: {body}");
    }
    let enrollment: EnrollmentResponse = response
        .json()
        .await
        .context("reading the node enrollment response")?;
    let plaintext =
        pq_envelope::open_bootstrap(identity.kem(), ENROLL_RESPONSE_PURPOSE, &enrollment.sealed)
            .context("opening the sealed enrollment response")?;
    let payload: EnrollmentPayload =
        serde_json::from_slice(&plaintext).context("decoding the enrollment response")?;
    if payload.ca_pem.trim() != config.ca_certificate.trim() {
        bail!("the panel CA certificate does not match the node config");
    }
    verify_binding(panel_identity, &payload.binding, &config.node_id, &identity)?;

    write_private(&key_path, &generated.key_pem)?;
    std::fs::write(&cert_path, payload.certificate_pem.as_bytes())
        .with_context(|| format!("writing {}", cert_path.display()))?;
    std::fs::write(&ca_path, config.ca_certificate.as_bytes())
        .with_context(|| format!("writing {}", ca_path.display()))?;
    std::fs::write(
        &binding_path,
        serde_json::to_vec(&payload.binding).context("encoding the node binding")?,
    )
    .with_context(|| format!("writing {}", binding_path.display()))?;
    Ok((identity, payload.binding))
}

fn verify_binding(
    panel: &IdentityPublic,
    binding: &NodeBinding,
    node_id: &str,
    identity: &IdentityKeypair,
) -> anyhow::Result<()> {
    pq_envelope::verify_node_binding(panel, binding)
        .context("the panel-signed node binding does not verify with the pinned panel identity")?;
    if binding.node_id.as_str() != node_id {
        bail!(
            "the panel signed a binding for node {} but this node is {node_id}",
            binding.node_id
        );
    }
    if binding.identity != identity.public() {
        bail!("the panel-signed binding does not match this node's identity");
    }
    Ok(())
}

fn write_private(path: &Path, contents: &str) -> anyhow::Result<()> {
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("securing {}", path.display()))?;
    }
    Ok(())
}

fn panel_client(config: &AgentConfig) -> anyhow::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(30));
    if !config.ca_certificate.trim().is_empty() {
        let ca = reqwest::Certificate::from_pem(config.ca_certificate.as_bytes())
            .context("parsing the node config CA certificate")?;
        builder = builder.add_root_certificate(ca);
    }
    builder.build().context("building the panel HTTP client")
}

async fn fetch_desired_config(
    client: Arc<NodeE2eeClient>,
    config: AgentConfig,
    server: Arc<ActionServer>,
) {
    if let Err(error) = client.report_reset().await {
        tracing::warn!(%error, "reporting the node reset to the panel failed");
    }
    let path = format!("/api/v1/node-agent/nodes/{}/configuration", config.node_id);
    loop {
        match client.get(&path).await {
            Ok(answer) if answer.is_success() => {
                match serde_json::from_slice::<Value>(&answer.body) {
                    Ok(view) => match desired_node_config(&view, &config) {
                        Ok(desired) => match server.apply_node_config(desired).await {
                            Ok(_) => {
                                tracing::info!("desired node configuration applied");
                                return;
                            }
                            Err(error) => {
                                tracing::warn!(
                                    ?error,
                                    "applying desired node configuration failed; retrying"
                                );
                            }
                        },
                        Err(error) => {
                            tracing::warn!(
                                %error,
                                "decoding desired node configuration failed; retrying"
                            );
                        }
                    },
                    Err(error) => {
                        tracing::warn!(
                            %error,
                            "reading desired node configuration failed; retrying"
                        );
                    }
                }
            }
            Ok(answer) => {
                tracing::warn!(
                    status = %answer.status,
                    "the panel refused the node configuration read; retrying"
                );
            }
            Err(error) => {
                tracing::warn!(%error, "fetching the node configuration failed; retrying");
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn desired_node_config(value: &Value, config: &AgentConfig) -> anyhow::Result<ApiNodeConfig> {
    let id = string_field(value, "id")?;
    if id != config.node_id {
        bail!(
            "the panel returned configuration for node {} but this node is {}",
            id,
            config.node_id
        );
    }
    let data_roots: agent_api::DataRoots =
        serde_json::from_value(field(value, "data_roots")?.clone())
            .context("decoding node data roots")?;
    let data_endpoint = desired_data_endpoint(field(value, "data_endpoint")?)?;
    let storage_locations: Vec<ApiStorageLocation> = serde_json::from_value(
        value
            .get("storage_locations")
            .cloned()
            .unwrap_or_else(|| json!([])),
    )
    .context("decoding node storage locations")?;
    let incus: agent_api::IncusConfig =
        serde_json::from_value(value.get("incus").cloned().unwrap_or_else(|| json!({})))
            .context("decoding node Incus configuration")?;
    Ok(ApiNodeConfig {
        node_id: id,
        name: string_field(value, "name")?,
        hostname: string_field(value, "hostname")?,
        port: u16_field(value, "port")?,
        scheme: string_field(value, "scheme")?,
        behind_proxy: bool_field(value, "behind_proxy").unwrap_or(false),
        daemon_listen_port: u16_field(value, "daemon_listen_port")?,
        daemon_connect_port: u16_field(value, "daemon_connect_port")?,
        daemon_sftp_port: u16_field(value, "daemon_sftp_port")?,
        sftp_alias: optional_string_field(value, "sftp_alias"),
        base_directory: string_field(value, "base_directory")?,
        data_roots,
        data_endpoint,
        allowed_storage_parents: string_vec_field(value, "allowed_storage_parents"),
        storage_locations,
        upload_size_bytes: u64_field(value, "upload_size_bytes").unwrap_or(0),
        public: bool_field(value, "public").unwrap_or(false),
        description: optional_string_field(value, "description"),
        tags: string_vec_field(value, "tags"),
        incus,
        wings: WingsConfig::default(),
    })
}

fn desired_data_endpoint(value: &Value) -> anyhow::Result<ApiDataEndpoint> {
    let public_base_url = string_field(value, "public_base_url")?;
    let console_url = optional_string_field(value, "console_url");
    let files_url = optional_string_field(value, "files_url");
    let listen_address = string_field(value, "listen_address")?;
    let tls_value = field(value, "tls")?;
    let mode = string_field(tls_value, "mode")?;
    let (tls, certificate_path, key_path) = match mode.as_str() {
        "certificate" => (
            ApiDataTlsMode::Certificate,
            Some(string_field(tls_value, "certificate_path")?),
            Some(string_field(tls_value, "key_path")?),
        ),
        "external" => (ApiDataTlsMode::External, None, None),
        other => bail!("unknown data TLS mode `{other}`"),
    };
    let relay_policy = match value
        .get("relay_policy")
        .and_then(Value::as_str)
        .unwrap_or("fallback")
    {
        "fallback" => ApiRelayPolicy::Fallback,
        "always" => ApiRelayPolicy::Always,
        "never" => ApiRelayPolicy::Never,
        other => bail!("unknown relay policy `{other}`"),
    };
    Ok(ApiDataEndpoint {
        public_base_url,
        console_url,
        files_url,
        listen_address,
        tls,
        certificate_path,
        key_path,
        relay_policy,
    })
}

fn field<'a>(value: &'a Value, key: &str) -> anyhow::Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| anyhow::anyhow!("node configuration is missing `{key}`"))
}

fn string_field(value: &Value, key: &str) -> anyhow::Result<String> {
    field(value, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow::anyhow!("node configuration field `{key}` is not a string"))
}

fn optional_string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn u64_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

fn u16_field(value: &Value, key: &str) -> anyhow::Result<u16> {
    let number = u64_field(value, key)
        .ok_or_else(|| anyhow::anyhow!("node configuration is missing `{key}`"))?;
    u16::try_from(number)
        .map_err(|_| anyhow::anyhow!("node configuration field `{key}` is out of range"))
}

fn bool_field(value: &Value, key: &str) -> Option<bool> {
    value.get(key).and_then(Value::as_bool)
}

fn string_vec_field(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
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
    config_join: Option<JoinHandle<()>>,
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
        if let Some(join) = self.config_join.take() {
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
    let (identity, _binding) = ensure_node_certificate(&config).await?;
    let panel_identity = config
        .panel_identity
        .clone()
        .ok_or_else(|| anyhow::anyhow!("node config is missing panel_identity"))?;
    let tls = ControlTls::from_paths(
        &Path::new(&config.pki_dir).join(NODE_CERT_FILE),
        &Path::new(&config.pki_dir).join(NODE_KEY_FILE),
        &Path::new(&config.pki_dir).join(CA_FILE),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
    .with_context(|| {
        format!(
            "reading the node certificate material from {}",
            config.pki_dir
        )
    })?;
    let panel_http = panel_client(&config).context("building the panel HTTP client")?;
    let e2ee_client = Arc::new(
        NodeE2eeClient::new(
            config.panel_url.clone(),
            config.node_id.clone(),
            Arc::new(identity.clone()),
            panel_identity.clone(),
            Arc::new(SystemClock),
        )
        .with_http_client(panel_http),
    );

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
            let real = providers::registry(&config, &e2ee_client)?;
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

    let ticket_key = pq_envelope::derive_node_ticket_key(&identity)
        .context("deriving the node data-port ticket key")?;
    let tickets = Arc::new(TicketManager::new(
        ticket_key.to_vec(),
        Arc::new(SystemClock),
    ));
    let wings_config_path = std::env::var("AGENT_WINGS_CONFIG_PATH")
        .map_or_else(|_| PathBuf::from("/etc/pelican/config.yml"), PathBuf::from);
    let wings_credentials = WingsCredentials {
        token_id: config.token_id.clone(),
        token: config.token.clone(),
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

    let e2ee = Arc::new(NodeE2ee::new(
        config.node_id.clone(),
        Arc::new(identity.clone()),
        panel_identity.clone(),
        Arc::new(SessionCache::default()),
        Arc::new(SystemClock),
    ));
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
    .with_transfer_verifier(Arc::new(agent_core::TransferVerifier::new(
        panel_identity.signing().clone(),
        config.node_id.clone(),
        Arc::new(SystemClock),
        config.upload_limit_bytes,
    )))
    .with_upload_limit_bytes(config.upload_limit_bytes)
    .with_ticket_manager(tickets)
    .with_e2ee(Arc::clone(&e2ee))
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
    let config_join = Some(tokio::spawn(fetch_desired_config(
        Arc::clone(&e2ee_client),
        config.clone(),
        Arc::clone(&server),
    )));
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
        config_join,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn binding_for(panel: &IdentityKeypair, node: &IdentityKeypair, node_id: &str) -> NodeBinding {
        pq_envelope::sign_node_binding(panel, node_id, &node.public(), 1_766_400_000_000)
            .expect("binding")
    }

    #[test]
    fn a_binding_signed_by_another_panel_is_refused() {
        let panel = IdentityKeypair::generate().expect("panel");
        let other = IdentityKeypair::generate().expect("other panel");
        let node = IdentityKeypair::generate().expect("node");
        let binding = binding_for(&panel, &node, "node-1");
        let error = verify_binding(&other.public(), &binding, "node-1", &node)
            .expect_err("another panel is refused");
        assert!(error.to_string().contains("does not verify"), "{error}");
    }

    #[test]
    fn a_binding_for_another_node_or_identity_is_refused() {
        let panel = IdentityKeypair::generate().expect("panel");
        let node = IdentityKeypair::generate().expect("node");
        let other_node = IdentityKeypair::generate().expect("other node");
        let binding = binding_for(&panel, &node, "node-1");
        assert!(verify_binding(&panel.public(), &binding, "node-2", &node).is_err());
        assert!(verify_binding(&panel.public(), &binding, "node-1", &other_node).is_err());
    }
}
