//! `WingsProvider`: `InstanceProvider` adapter over the Wings fork.
//!
//! Wings runs game servers. It fetches each server's configuration from the
//! panel; here the agent stands in for the panel, so `wings-shim` answers that
//! call with the data the agent received over gRPC, and this provider drives the
//! fork's own HTTP surface.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_core::location::{LocationKind, LocationPurpose};
use agent_core::status::{
    InstanceSnapshot, LocationSnapshot, ProviderStatus, ServiceHealth, StatusProvider,
};
use std::time::{Duration, Instant};

use agent_core::backups::{
    BackupArchive, BackupProgressSink, BackupStatus, CreateBackupRequest, DeleteBackupRequest,
    DownloadBackupRequest, RestoreBackupRequest, STORE_NODE_LOCAL, STORE_S3,
};
use agent_core::console::{ConsoleProvider, VncSession};
use agent_core::firewall::PrivateNetwork;
use agent_core::kind::InstanceKind;
use agent_core::lifecycle::{
    CloneRequest, InstanceConfiguration, LifecycleProvider, MigrateDiskRequest, MigrateRequest,
    RebuildRequest, ResizeRequest,
};
use agent_core::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider};
use agent_core::network::{
    BandwidthUsage, FirewallRuleSpec, NetworkProvider, VpcSubnetConfig, VpcTunnelConfig,
};
use agent_core::passthrough::{PassthroughDeviceInfo, PassthroughKind, PassthroughProvider};
use agent_core::provider::{
    ActivityRecord, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::spec::InstanceSpec;
use agent_core::state::InstanceState;
use agent_core::stats::InstanceStats;
use agent_core::storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, StorageProvider,
    VolumeInfo,
};
use agent_core::transfer::{ExportRequest, ImportRequest, TransferProvider};
use agent_core::{BackupStoreAdapter, BackupStores, S3BackupStore};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use wings_shim::{
    BackupRecord, GameRuntimeSpec, InstallScript, RestoreRecord, RuntimeResources, ServerRecord,
    Shim,
};

use crate::files::{
    ArchiveEntry, ExtractedEntry, ExtractedKind, HttpFetcher, UrlFetcher, archive_tree,
    build_archive, extract_entries, read_archive,
};
use crate::{WingsClient, WingsError};
use agent_core::files::{FileError, RootPath};

/// The default directory Wings keeps server files in.
const DEFAULT_DATA_DIRECTORY: &str = "/var/lib/pelican/volumes";
/// How long the agent waits for Wings to report a backup outcome.
const BACKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(30);
/// How long the agent waits for Wings to report a restore outcome.
const RESTORE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(30);
/// How long a measured server directory size stays fresh.
const DISK_USAGE_TTL: Duration = Duration::from_secs(15);
/// The file under the data directory that keeps provider state across restarts.
const STATE_FILE: &str = ".leaf-servers.json";

/// The provider that hosts game servers on the Wings fork.
#[derive(Clone)]
pub struct WingsProvider {
    client: WingsClient,
    shim: Shim,
    data_directory: PathBuf,
    fetcher: Arc<dyn UrlFetcher>,
    backup_stores: BackupStores,
    servers: Arc<Mutex<BTreeMap<String, ServerState>>>,
    networks: Arc<dyn crate::network::ContainerNetworkProvisioner>,
    ports: Arc<dyn crate::network::ContainerPortInspector>,
    disk_usage: Arc<Mutex<BTreeMap<String, DiskUsageSample>>>,
}

/// One measured server directory size and when it was taken.
#[derive(Debug, Clone, Copy)]
struct DiskUsageSample {
    bytes: u64,
    measured_at: Instant,
}

/// What the provider tracks for one server.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServerState {
    spec: InstanceSpec,
    record: ServerRecord,
    install_logs: String,
}

impl WingsProvider {
    /// A provider talking to Wings through `client`, publishing each server's
    /// configuration to `shim` so the fork fetches it from there.
    #[must_use]
    pub fn new(client: WingsClient, shim: Shim) -> Self {
        let provider = Self {
            client,
            shim,
            data_directory: PathBuf::from(DEFAULT_DATA_DIRECTORY),
            fetcher: Arc::new(HttpFetcher),
            backup_stores: BackupStores::new(),
            servers: Arc::new(Mutex::new(BTreeMap::new())),
            networks: Arc::new(crate::network::DockerCliNetworkProvisioner),
            ports: Arc::new(crate::network::DockerCliContainerPortInspector),
            disk_usage: Arc::new(Mutex::new(BTreeMap::new())),
        };
        provider.load_state();
        provider
    }

    /// Replace the per-container Docker network provisioner.
    #[must_use]
    pub fn with_network_provisioner(
        mut self,
        networks: Arc<dyn crate::network::ContainerNetworkProvisioner>,
    ) -> Self {
        self.networks = networks;
        self
    }

    /// Replace the Docker host port binding inspector.
    #[must_use]
    pub fn with_port_inspector(
        mut self,
        ports: Arc<dyn crate::network::ContainerPortInspector>,
    ) -> Self {
        self.ports = ports;
        self
    }

    /// Whether an existing game container still publishes Docker host ports.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when Docker cannot be inspected.
    pub async fn needs_firewall_recreate(&self, id: &ExternalId) -> Result<bool, DomainError> {
        self.ports.host_port_bindings(id.as_str()).await
    }

    /// Recreate a game container through Wings so its Docker host port
    /// bindings are dropped and it moves to its private bridge.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and
    /// [`DomainError::Unavailable`] when Wings refuses or the container still
    /// publishes host ports afterwards.
    pub async fn recreate_for_firewall(&self, id: &ExternalId) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        if !self.servers().contains_key(uuid) {
            return Err(DomainError::not_found("instance"));
        }
        self.update_settings(uuid, |settings| {
            if let Some(allocations) = settings
                .get_mut("allocations")
                .and_then(Value::as_object_mut)
            {
                allocations.insert("firewall_owned_ports".to_owned(), Value::Bool(true));
            }
        });
        self.client
            .sync(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        let server = self
            .client
            .server(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        let signal = if state_of(&server.state) == InstanceState::Running {
            "restart"
        } else {
            "start"
        };
        self.client
            .power(uuid, signal)
            .await
            .map_err(|error| domain_error(&error))?;
        if self.ports.host_port_bindings(uuid).await? {
            return Err(DomainError::unavailable(
                "the container still publishes Docker host ports after recreation",
            ));
        }
        Ok(())
    }

    /// Use `directory` as the parent of every server's base directory.
    #[must_use]
    pub fn with_data_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.data_directory = directory.into();
        self.load_state();
        self
    }

    /// The file that keeps the provider state across agent restarts.
    fn state_path(&self) -> PathBuf {
        self.data_directory.join(STATE_FILE)
    }

    /// Restore the servers persisted by a previous agent process and publish
    /// their records to the shim, so Wings can fetch and sync them.
    fn load_state(&self) {
        let Ok(bytes) = std::fs::read(self.state_path()) else {
            return;
        };
        let Ok(states) = serde_json::from_slice::<BTreeMap<String, ServerState>>(&bytes) else {
            return;
        };
        let mut servers = self.servers();
        for (uuid, state) in states {
            self.shim.put(state.record.clone());
            servers.insert(uuid, state);
        }
    }

    /// Write the provider state so a restart can restore the servers.
    fn save_state(&self) {
        let states = self.servers().clone();
        let Ok(bytes) = serde_json::to_vec(&states) else {
            return;
        };
        if std::fs::create_dir_all(&self.data_directory).is_err() {
            return;
        }
        let temporary = self.data_directory.join(format!("{STATE_FILE}.tmp"));
        if std::fs::write(&temporary, bytes).is_err() {
            return;
        }
        let _ = std::fs::rename(temporary, self.state_path());
    }

    /// Replace the HTTP client used to pull remote files into a server.
    #[must_use]
    pub fn with_url_fetcher(mut self, fetcher: Arc<dyn UrlFetcher>) -> Self {
        self.fetcher = fetcher;
        self
    }

    /// Replace the backup store registry, for example with extension adapters.
    #[must_use]
    pub fn with_backup_stores(mut self, stores: BackupStores) -> Self {
        self.backup_stores = stores;
        self
    }
}

/// Turn a file operation failure into the domain's vocabulary.
fn transfer_error(error: &FileError) -> DomainError {
    match error {
        FileError::NotFound(_) => DomainError::not_found("instance"),
        FileError::InvalidPath(_) | FileError::InvalidPermissions(_) => {
            DomainError::validation("archive", error.to_string())
        }
        other => DomainError::unavailable(other.to_string()),
    }
}

/// Whether a backup store schema is served by an extension adapter.
fn is_extension_schema(schema: &str) -> bool {
    schema != STORE_NODE_LOCAL && schema != STORE_S3
}

/// The metadata entry at the root of a transfer archive.
const TRANSFER_METADATA: &str = "leaf-transfer.json";
/// The directory prefix under which transfer archives carry the server files.
const TRANSFER_DATA_PREFIX: &str = "data";

/// Encode the server's spec and shim record as transfer metadata.
fn transfer_metadata(spec: &InstanceSpec, record: &ServerRecord) -> Value {
    let extras = spec
        .extras()
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect::<serde_json::Map<_, _>>();
    json!({
        "version": 1,
        "spec": {
            "cores": spec.cores(),
            "memory_mb": spec.memory_mb(),
            "disk_gb": spec.disk_gb(),
            "image": spec.image(),
            "extras": Value::Object(extras),
        },
        "record": {
            "settings": record.runtime.settings,
            "process_configuration": record.runtime.process_configuration,
            "install": {
                "container_image": record.runtime.install.container_image,
                "entrypoint": record.runtime.install.entrypoint,
                "script": record.runtime.install.script,
            },
        },
    })
}

/// Rebuild the spec and shim record from transfer metadata.
fn parse_transfer_metadata(
    uuid: &str,
    metadata: &Value,
) -> Result<(InstanceSpec, ServerRecord), DomainError> {
    let spec = metadata
        .get("spec")
        .and_then(Value::as_object)
        .ok_or_else(|| DomainError::validation("archive", "missing the server spec"))?;
    let number = |key: &str| {
        spec.get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| DomainError::validation("archive", format!("missing spec.{key}")))
    };
    let cores = u32::try_from(number("cores")?)
        .map_err(|_| DomainError::validation("archive", "cores is out of range"))?;
    let memory_mb = number("memory_mb")?;
    let disk_gb = number("disk_gb")?;
    let image = spec
        .get("image")
        .and_then(Value::as_str)
        .ok_or_else(|| DomainError::validation("archive", "missing spec.image"))?
        .to_owned();
    let extras = spec
        .get("extras")
        .and_then(Value::as_object)
        .map_or_default(|extras| {
            extras
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_owned()))
                })
                .collect::<BTreeMap<_, _>>()
        });
    let spec = InstanceSpec::new(InstanceKind::Game, cores, memory_mb, disk_gb, image, extras)?;

    let record = metadata
        .get("record")
        .and_then(Value::as_object)
        .ok_or_else(|| DomainError::validation("archive", "missing the server record"))?;
    let settings = record
        .get("settings")
        .cloned()
        .filter(Value::is_object)
        .ok_or_else(|| DomainError::validation("archive", "missing the server settings"))?;
    let process_configuration = record
        .get("process_configuration")
        .cloned()
        .unwrap_or(Value::Null);
    let install = record
        .get("install")
        .and_then(Value::as_object)
        .ok_or_else(|| DomainError::validation("archive", "missing the install script"))?;
    let text = |key: &str| {
        install
            .get(key)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| DomainError::validation("archive", format!("missing install.{key}")))
    };
    let record = ServerRecord {
        uuid: uuid.to_owned(),
        kind: InstanceKind::Game,
        resources: RuntimeResources {
            cores: spec.cores(),
            memory_mb: spec.memory_mb(),
            disk_gb: spec.disk_gb(),
        },
        image: spec.image().to_owned(),
        network_addresses: Vec::new(),
        runtime: GameRuntimeSpec {
            settings,
            process_configuration,
            install: InstallScript {
                container_image: text("container_image")?,
                entrypoint: text("entrypoint")?,
                script: text("script")?,
            },
        },
        state: InstanceState::Stopped,
    };
    Ok((spec, record))
}

/// Split an archive's server files from its transfer metadata.
fn split_transfer_archive(
    entries: Vec<ExtractedEntry>,
) -> Result<(Option<Value>, Vec<ExtractedEntry>), DomainError> {
    let mut metadata = None;
    let mut files = Vec::new();
    let metadata_path = format!("/{TRANSFER_METADATA}");
    let data_prefix = format!("/{TRANSFER_DATA_PREFIX}/");
    for entry in entries {
        let path = entry.path.as_str();
        if path == metadata_path {
            if let ExtractedKind::File { content } = &entry.kind {
                metadata = Some(
                    serde_json::from_slice::<Value>(content)
                        .map_err(|error| DomainError::validation("archive", error.to_string()))?,
                );
            }
            continue;
        }
        let Some(rest) = path.strip_prefix(&data_prefix) else {
            continue;
        };
        files.push(ExtractedEntry {
            path: RootPath::parse(rest)
                .map_err(|error| DomainError::validation("archive", error.to_string()))?,
            kind: entry.kind,
            mode: entry.mode,
        });
    }
    Ok((metadata, files))
}

impl WingsProvider {
    /// The base directory for one server's files.
    pub(crate) fn server_root(&self, id: &ExternalId) -> PathBuf {
        self.data_directory.join(id.as_str())
    }

    /// The bytes used by this server's own files, measured on the node and
    /// cached briefly. Wings' utilization block only tracks writes made
    /// through its file manager, so its `disk_bytes` misses files the server
    /// writes itself.
    async fn disk_used_bytes(&self, id: &ExternalId) -> u64 {
        let cached = self
            .disk_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id.as_str())
            .filter(|sample| sample.measured_at.elapsed() < DISK_USAGE_TTL)
            .map(|sample| sample.bytes);
        if let Some(bytes) = cached {
            return bytes;
        }
        let root = self.server_root(id);
        let bytes = tokio::task::spawn_blocking(move || directory_size(&root))
            .await
            .unwrap_or(0);
        self.disk_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                id.as_str().to_owned(),
                DiskUsageSample {
                    bytes,
                    measured_at: Instant::now(),
                },
            );

        bytes
    }

    /// The HTTP client used to pull remote files into a server.
    pub(crate) fn fetcher(&self) -> &Arc<dyn UrlFetcher> {
        &self.fetcher
    }

    fn servers(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, ServerState>> {
        self.servers
            .lock()
            .expect("no task panics while holding this lock")
    }

    /// Rewrite one server's shim settings and publish them to Wings.
    fn update_settings(&self, uuid: &str, mutate: impl FnOnce(&mut Value)) {
        let record = {
            let mut servers = self.servers();
            let Some(state) = servers.get_mut(uuid) else {
                return;
            };
            mutate(state.record.settings_mut());
            state.record.clone()
        };
        self.shim.put(record);
        self.save_state();
    }
}

/// The uuid Wings uses for a server, which is the external id.
fn uuid_of(id: &ExternalId) -> &str {
    id.as_str()
}

/// Sum the regular file sizes under `path`, never following symlinks.
fn directory_size(path: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0_u64;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            total = total.saturating_add(directory_size(&entry.path()));
        } else if metadata.is_file() {
            total = total.saturating_add(metadata.len());
        }
    }

    total
}

/// Turn a client failure into the domain's vocabulary.
fn domain_error(error: &WingsError) -> DomainError {
    match error {
        WingsError::Refused { status, .. } if *status == 404 => DomainError::not_found("instance"),
        WingsError::Refused { status, detail } if *status == 409 => {
            DomainError::conflict(detail.clone())
        }
        WingsError::Refused {
            status: 422,
            detail,
        } => DomainError::validation("server", detail.clone()),
        WingsError::Refused { detail, .. } | WingsError::Transport(detail) => {
            DomainError::unavailable(detail.clone())
        }
    }
}

/// The Docker bridge name Wings uses for a server's outgoing IP.
fn outgoing_network_name(ip: &str) -> String {
    format!("ip-{}", ip.replace(['.', ':'], "-"))
}

/// The agent's state for a Wings environment state.
fn state_of(name: &str) -> InstanceState {
    match name {
        "running" => InstanceState::Running,
        "starting" => InstanceState::Starting,
        "stopping" => InstanceState::Stopping,
        "installing" | "restoring_backup" => InstanceState::Provisioning,
        "offline" => InstanceState::Stopped,
        _ => InstanceState::Error,
    }
}

/// Build the settings document Wings reads for a game server.
fn settings_for(uuid: &str, spec: &InstanceSpec) -> Value {
    let extras = spec.extras();
    let port = extras
        .get("port")
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(25565);
    let ip = extras
        .get("ip")
        .cloned()
        .unwrap_or_else(|| "0.0.0.0".to_owned());
    let name = extras
        .get("name")
        .cloned()
        .unwrap_or_else(|| uuid.to_owned());
    let invocation = extras
        .get("invocation")
        .cloned()
        .unwrap_or_else(|| "echo Server started; sleep infinity".to_owned());
    let skip_scripts = extras
        .get("skip_install_scripts")
        .is_some_and(|value| value == "true");

    let environment = environment_for(
        spec,
        json!({
            "SERVER_MEMORY": spec.memory_mb().to_string(),
            "SERVER_PORT": port.to_string(),
            "SERVER_IP": ip,
        }),
    );

    json!({
        "uuid": uuid,
        "id": 1,
        "meta": { "name": name },
        "suspended": false,
        "invocation": invocation,
        "skip_egg_scripts": skip_scripts,
        "environment": environment,
        "labels": {},
        "allocations": {
            "force_outgoing_ip": ip != "0.0.0.0",
            "firewall_owned_ports": true,
            "default": { "ip": ip, "port": port },
            "mappings": { ip: [port] },
        },
        "build": {
            "memory_limit": spec.memory_mb(),
            "swap": 0,
            "io_weight": 500,
            "cpu_limit": spec.cores() * 100,
            "disk_space": spec.disk_gb() * 1024,
            "threads": "",
            "oom_killer": false,
        },
        "crash_detection_enabled": false,
        "mounts": [],
        "egg": { "id": "1", "file_denylist": [] },
        "container": { "image": spec.image() },
    })
}
/// Merge the panel's environment extras over the base `SERVER_*` values.
fn environment_for(spec: &InstanceSpec, base: Value) -> Value {
    let Some(Value::Object(extra)) = spec
        .extras()
        .get("environment")
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
    else {
        return base;
    };
    let mut merged = base.as_object().cloned().unwrap_or_default();
    merged.extend(extra);
    Value::Object(merged)
}

/// Build the process configuration document Wings reads for a game server.
fn process_configuration_for(spec: &InstanceSpec) -> Value {
    if let Some(configured) = spec
        .extras()
        .get("process_configuration")
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(Value::is_object)
    {
        return configured;
    }
    let done = spec.extras().get("startup_done").map_or_else(
        || vec!["Server started".to_owned()],
        |line| vec![line.clone()],
    );
    let stop = spec
        .extras()
        .get("stop_command")
        .cloned()
        .unwrap_or_else(|| "stop".to_owned());

    json!({
        "startup": { "done": done, "user_interaction": [], "strip_ansi": false },
        "stop": { "type": "command", "value": stop },
        "configs": [],
    })
}

/// Build the install script Wings runs for a game server.
fn install_for(spec: &InstanceSpec) -> InstallScript {
    let extras = spec.extras();
    InstallScript {
        container_image: extras
            .get("install_image")
            .cloned()
            .unwrap_or_else(|| "alpine:3.22".to_owned()),
        entrypoint: extras
            .get("install_entrypoint")
            .cloned()
            .unwrap_or_else(|| "ash".to_owned()),
        script: extras
            .get("install_script")
            .cloned()
            .unwrap_or_else(|| "echo installed\n".to_owned()),
    }
}

/// Build the complete shim record for a game server.
fn record_for(uuid: &str, spec: &InstanceSpec) -> ServerRecord {
    ServerRecord {
        uuid: uuid.to_owned(),
        kind: spec.kind(),
        resources: RuntimeResources {
            cores: spec.cores(),
            memory_mb: spec.memory_mb(),
            disk_gb: spec.disk_gb(),
        },
        image: spec.image().to_owned(),
        network_addresses: network_addresses_for_spec(spec),
        runtime: GameRuntimeSpec {
            settings: settings_for(uuid, spec),
            process_configuration: process_configuration(spec),
            install: install_for(spec),
        },
        state: InstanceState::Stopped,
    }
}

/// The network addresses a game server's spec names.
fn network_addresses_for_spec(spec: &InstanceSpec) -> Vec<String> {
    let Some(port) = spec.extras().get("port") else {
        return Vec::new();
    };
    let ip = spec.extras().get("ip").map_or("0.0.0.0", String::as_str);
    vec![format!("{ip}:{port}")]
}

/// Small helper so the record builder reads in one expression.
fn process_configuration(spec: &InstanceSpec) -> Value {
    process_configuration_for(spec)
}

/// Build the shim record from a full instance configuration.
fn record_for_config(
    uuid: &str,
    spec: &InstanceSpec,
    config: &InstanceConfiguration,
    suspended: bool,
) -> ServerRecord {
    let mut settings = settings_for(uuid, spec);
    settings["environment"] = serde_json::to_value(&config.environment).unwrap_or(Value::Null);
    settings["invocation"] = Value::String(config.startup.clone());
    settings["suspended"] = Value::Bool(suspended);
    settings["container"] = json!({ "image": config.image });
    settings["build"] = json!({
        "memory_limit": config.memory_mb,
        "swap": 0,
        "io_weight": 500,
        "cpu_limit": config.cores * 100,
        "disk_space": config.disk_gb * 1024,
        "threads": "",
        "oom_killer": false,
    });
    let primary = config
        .allocations
        .iter()
        .find(|allocation| allocation.primary)
        .or_else(|| config.allocations.first());
    let mut mappings: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for allocation in &config.allocations {
        mappings
            .entry(allocation.ip.clone())
            .or_default()
            .push(allocation.port);
    }
    let force_outgoing_ip = primary.is_some_and(|allocation| allocation.ip != "0.0.0.0");
    settings["allocations"] = json!({
        "force_outgoing_ip": force_outgoing_ip,
        "firewall_owned_ports": true,
        "default": primary.map_or(Value::Null, |allocation| json!({
            "ip": allocation.ip,
            "port": allocation.port,
        })),
        "mappings": mappings,
    });
    let mounts = config
        .mounts
        .iter()
        .map(|mount| {
            json!({
                "source": mount.source,
                "target": mount.target,
                "read_only": mount.read_only,
            })
        })
        .collect::<Vec<_>>();
    settings["mounts"] = Value::Array(mounts);
    let process_configuration = serde_json::from_str::<Value>(&config.process_configuration)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| process_configuration_for(spec));

    ServerRecord {
        uuid: uuid.to_owned(),
        kind: InstanceKind::Game,
        resources: RuntimeResources {
            cores: config.cores,
            memory_mb: config.memory_mb,
            disk_gb: config.disk_gb,
        },
        image: config.image.clone(),
        network_addresses: config
            .allocations
            .iter()
            .map(|allocation| format!("{}:{}", allocation.ip, allocation.port))
            .collect(),
        runtime: GameRuntimeSpec {
            settings,
            process_configuration,
            install: install_for(spec),
        },
        state: InstanceState::Stopped,
    }
}

#[async_trait]
impl InstanceProvider for WingsProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Game]
    }

    fn drain_activity(&self) -> Vec<ActivityRecord> {
        self.shim
            .drain_activity()
            .into_iter()
            .map(|record| ActivityRecord {
                user: record.user,
                server: record.server,
                event: record.event,
                metadata_json: serde_json::to_string(&record.metadata)
                    .unwrap_or_else(|_| "{}".to_owned()),
                ip: record.ip,
                timestamp: record.timestamp,
            })
            .collect()
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        if spec.kind() != InstanceKind::Game {
            return Err(DomainError::validation(
                "kind",
                format!("wings hosts game servers, not {}", spec.kind()),
            ));
        }

        // The panel names the server's uuid in the spec's extras, so the panel's
        // id and Wings' id are the same string. A caller without one still gets
        // a server: the provider mints a v4 id, which is what Wings accepts.
        let uuid = spec
            .extras()
            .get("uuid")
            .cloned()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let allocation_ip = spec
            .extras()
            .get("ip")
            .cloned()
            .unwrap_or_else(|| "0.0.0.0".to_owned());
        if allocation_ip != "0.0.0.0" {
            let private = match PrivateNetwork::for_instance(InstanceKind::Game, &uuid) {
                Ok(private) => private,
                Err(error) => {
                    progress.failed(&error).await;
                    return Err(error);
                }
            };
            if let Err(error) = self
                .networks
                .ensure_network(
                    &outgoing_network_name(&allocation_ip),
                    &private.cidr(),
                    &private.gateway().to_string(),
                    &private.v6_cidr(),
                    &private.v6_gateway().to_string(),
                )
                .await
            {
                self.shim.remove(&uuid);
                progress.failed(&error).await;
                return Err(error);
            }
        }

        let record = record_for(&uuid, &spec);
        self.shim.put(record.clone());

        progress
            .step("asking wings to install the server", Some(10))
            .await;

        if let Err(error) = self.client.create(&uuid, true).await {
            self.shim.remove(&uuid);
            let error = domain_error(&error);
            progress.failed(&error).await;

            return Err(error);
        }

        progress
            .step("waiting for wings to start the server", Some(50))
            .await;

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
        loop {
            match self.client.server(&uuid).await {
                Ok(server) => match state_of(&server.state) {
                    InstanceState::Running => break,
                    InstanceState::Error => {
                        let error = DomainError::unavailable("wings reported the server failed");
                        progress.failed(&error).await;
                        return Err(error);
                    }
                    _ => {}
                },
                Err(WingsError::Refused { status: 404, .. }) => {}
                Err(error) => {
                    let error = domain_error(&error);
                    progress.failed(&error).await;
                    return Err(error);
                }
            }
            if tokio::time::Instant::now() >= deadline {
                let error = DomainError::unavailable("wings did not start the server in time");
                progress.failed(&error).await;
                return Err(error);
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }

        if let Err(error) = std::fs::create_dir_all(self.data_directory.join(&uuid)) {
            let error =
                DomainError::unavailable(format!("cannot create the server directory: {error}"));
            progress.failed(&error).await;

            return Err(error);
        }

        progress.step("the server is running", Some(90)).await;

        self.servers().insert(
            uuid.clone(),
            ServerState {
                spec,
                record,
                install_logs: String::new(),
            },
        );
        self.save_state();
        let id = ExternalId::new(uuid);
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        let allocation_ip = self
            .servers()
            .get(uuid_of(id))
            .and_then(|state| state.spec.extras().get("ip").cloned());
        self.client
            .delete(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;
        self.shim.remove(uuid_of(id));
        self.servers().remove(uuid_of(id));
        if let Some(ip) = allocation_ip.filter(|ip| ip != "0.0.0.0") {
            // The instance is already gone; a leftover bridge is preferable
            // to reporting a failed delete.
            let _ = self
                .networks
                .remove_network(&outgoing_network_name(&ip))
                .await;
        }
        self.save_state();

        Ok(())
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let signal = match action {
            PowerAction::Start => "start",
            PowerAction::Stop => "stop",
            PowerAction::Restart => "restart",
            PowerAction::ForceStop => "kill",
        };

        self.client
            .power(uuid_of(id), signal)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        let server = self
            .client
            .server(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        Ok(state_of(&server.state))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let server = self
            .client
            .server(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        let limit = if server.utilization.memory_limit_bytes > 0 {
            server.utilization.memory_limit_bytes / (1024 * 1024)
        } else {
            server.configuration.build.memory_limit
        };

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: server.utilization.cpu_absolute,
            memory_used_mb: server.utilization.memory_bytes / (1024 * 1024),
            memory_limit_mb: limit.max(1),
            disk_used_bytes: self.disk_used_bytes(id).await,
            rx_bytes: server.utilization.network.rx_bytes,
            tx_bytes: server.utilization.network.tx_bytes,
            guest_ip: None,
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        self.client
            .console(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))
    }
}

#[async_trait]
impl StatusProvider for WingsProvider {
    fn supports_status(&self) -> bool {
        true
    }

    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        let servers = match self.client.servers().await {
            Ok(servers) => servers,
            Err(error) => {
                return Ok(ProviderStatus {
                    service: ServiceHealth {
                        service: "wings".to_owned(),
                        healthy: false,
                        version: None,
                        error: Some(error.to_string()),
                    },
                    ..ProviderStatus::default()
                });
            }
        };
        let instances = servers.into_iter().filter_map(instance_snapshot).collect();
        let locations = vec![self.data_location()];
        Ok(ProviderStatus {
            service: ServiceHealth {
                service: "wings".to_owned(),
                healthy: true,
                version: None,
                error: None,
            },
            instances,
            pools: Vec::new(),
            locations,
        })
    }
}

/// Turn one Wings server response into a snapshot reading.
fn instance_snapshot(server: crate::WingsServerResponse) -> Option<InstanceSnapshot> {
    let provider_id = server.configuration.uuid;
    if provider_id.is_empty() {
        return None;
    }
    let utilization = server.utilization;
    let memory_limit_mb = if utilization.memory_limit_bytes > 0 {
        Some(utilization.memory_limit_bytes / (1024 * 1024))
    } else if server.configuration.build.memory_limit > 0 {
        Some(server.configuration.build.memory_limit)
    } else {
        None
    };
    Some(InstanceSnapshot {
        provider_id,
        kind: InstanceKind::Game,
        state: state_of(&server.state),
        uptime_seconds: utilization.uptime / 1_000,
        rx_bytes: utilization.network.rx_bytes,
        tx_bytes: utilization.network.tx_bytes,
        cpu_percent: Some(utilization.cpu_absolute),
        memory_used_mb: Some(utilization.memory_bytes / (1024 * 1024)),
        memory_limit_mb,
        disk_used_bytes: Some(utilization.disk_bytes),
    })
}

/// The disk capacity and free space of the filesystem holding `path`.
fn host_capacity(path: &Path) -> Option<(u64, u64)> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let disk = disks
        .iter()
        .filter(|disk| canonical.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())?;
    Some((disk.total_space(), disk.available_space()))
}

impl WingsProvider {
    /// The game data location: the data directory with its capacity and usage.
    fn data_location(&self) -> LocationSnapshot {
        let used_bytes = directory_size(&self.data_directory);
        let (total_bytes, free_bytes) = host_capacity(&self.data_directory)
            .map_or((None, None), |(total, free)| (Some(total), Some(free)));
        LocationSnapshot {
            name: "game-data".to_owned(),
            kind: LocationKind::Directory,
            path: Some(self.data_directory.to_string_lossy().into_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
            total_bytes,
            used_bytes: Some(used_bytes),
            free_bytes,
        }
    }
}

impl agent_core::ExecProvider for WingsProvider {}
#[async_trait]
impl agent_core::BackupProvider for WingsProvider {
    fn supports_backups(&self) -> bool {
        true
    }
    async fn create_backup(
        &self,
        id: &ExternalId,
        request: CreateBackupRequest,
        mut progress: Box<dyn BackupProgressSink>,
    ) -> Result<BackupArchive, DomainError> {
        if request.backup_id.trim().is_empty() {
            return Err(DomainError::validation("backup_id", "must not be blank"));
        }
        if request.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be blank"));
        }
        let uuid = uuid_of(id);
        self.client
            .server(uuid)
            .await
            .map_err(|error| domain_error(&error))?;

        if is_extension_schema(request.store.schema()) {
            return self.create_extension_backup(id, request, progress).await;
        }
        let adapter = backup_adapter(request.store.schema())?;
        let location = if request.store.location().trim().is_empty() {
            format!("{uuid}/{}.tar.gz", request.backup_id)
        } else {
            request.store.location().to_owned()
        };
        let pelican_config = if request.configuration.is_empty() {
            Value::Null
        } else {
            let document: Value = serde_json::from_slice(&request.configuration)
                .map_err(|error| DomainError::validation("configuration", error.to_string()))?;
            if !document.is_object() {
                return Err(DomainError::validation(
                    "configuration",
                    "must be a JSON object",
                ));
            }
            document
        };

        let subscription = self
            .shim
            .track_backup(BackupRecord {
                backup_id: request.backup_id.clone(),
                server_uuid: uuid.to_owned(),
                node_id: self.shim.node_id().to_owned(),
                schema: request.store.schema().to_owned(),
                configuration: request.store.configuration().clone(),
                location: location.clone(),
            })
            .await;
        progress
            .step("asking wings to create the backup", Some(10))
            .await;

        let ignore = request.ignored_files.join("\n");
        if let Err(error) = self
            .client
            .start_backup(uuid, &request.backup_id, adapter, &ignore, pelican_config)
            .await
        {
            self.shim.untrack_backup(&request.backup_id).await;
            return Err(domain_error(&error));
        }

        progress
            .step("waiting for wings to finish the backup", Some(50))
            .await;
        let outcome = tokio::time::timeout(BACKUP_TIMEOUT, subscription.wait()).await;
        self.shim.untrack_backup(&request.backup_id).await;
        let report = match outcome {
            Ok(Some(report)) => report,
            Ok(None) => {
                return Err(DomainError::unavailable(
                    "wings stopped reporting the backup",
                ));
            }
            Err(_) => {
                return Err(DomainError::unavailable(
                    "wings did not report the backup in time",
                ));
            }
        };

        if report.successful {
            progress.step("the backup completed", Some(100)).await;
            Ok(BackupArchive {
                backup_id: request.backup_id,
                status: BackupStatus::Successful,
                size_bytes: report.size,
                checksum: report.checksum,
                location,
                completed_at_unix_ms: now_unix_ms(),
            })
        } else {
            Ok(BackupArchive {
                backup_id: request.backup_id,
                status: BackupStatus::Failed,
                size_bytes: 0,
                checksum: String::new(),
                location,
                completed_at_unix_ms: now_unix_ms(),
            })
        }
    }

    async fn delete_backup(
        &self,
        id: &ExternalId,
        request: DeleteBackupRequest,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        let location = request.store.require_location()?;
        match request.store.schema() {
            STORE_NODE_LOCAL => match self.client.delete_backup(uuid, &request.backup_id).await {
                Ok(()) => Ok(()),
                Err(WingsError::Refused { status: 404, .. }) => {
                    Err(DomainError::not_found("backup"))
                }
                Err(error) => Err(domain_error(&error)),
            },
            STORE_S3 => {
                let store = S3BackupStore::from_store(&request.store)?;
                store.delete(location).await
            }
            other if is_extension_schema(other) => {
                let adapter = self.backup_stores.open(&request.store)?;
                adapter.delete(location).await
            }
            other => Err(DomainError::unsupported(format!(
                "backup store schema `{other}`"
            ))),
        }
    }

    async fn restore_backup(
        &self,
        id: &ExternalId,
        request: RestoreBackupRequest,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        self.client
            .server(uuid)
            .await
            .map_err(|error| domain_error(&error))?;

        if is_extension_schema(request.store.schema()) {
            return self.restore_extension_backup(id, request).await;
        }
        let adapter = backup_adapter(request.store.schema())?;
        let location = request.store.require_location()?;
        if request.backup_id.is_empty() && request.store.schema() != STORE_S3 {
            return Err(DomainError::validation(
                "store",
                "a direct restore requires an S3 store",
            ));
        }
        let download_url = if adapter == "s3" {
            let store = S3BackupStore::from_store(&request.store)?;
            store.presign_get(location, wings_shim::PART_URL_EXPIRY_SECONDS)?
        } else {
            String::new()
        };
        let tracking_id = if request.backup_id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            request.backup_id.clone()
        };
        self.run_restore(uuid, &tracking_id, adapter, request.truncate, &download_url)
            .await
    }

    async fn restore_backup_from_url(
        &self,
        id: &ExternalId,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        if url.trim().is_empty() {
            return Err(DomainError::validation("url", "must not be blank"));
        }
        let uuid = uuid_of(id);
        self.client
            .server(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        let tracking_id = uuid::Uuid::new_v4().to_string();
        self.run_restore(uuid, &tracking_id, "s3", truncate, url)
            .await
    }

    async fn download_backup(
        &self,
        _id: &ExternalId,
        request: DownloadBackupRequest,
    ) -> Result<Vec<u8>, DomainError> {
        request.store.require_location()?;
        let adapter = self.backup_stores.open(&request.store)?;
        adapter.get(request.store.location()).await
    }
}

impl WingsProvider {
    /// Ask Wings to restore one archive and wait for its report.
    async fn run_restore(
        &self,
        uuid: &str,
        tracking_id: &str,
        adapter: &str,
        truncate: bool,
        download_url: &str,
    ) -> Result<(), DomainError> {
        let subscription = self
            .shim
            .track_restore(RestoreRecord {
                backup_id: tracking_id.to_owned(),
                server_uuid: uuid.to_owned(),
                node_id: self.shim.node_id().to_owned(),
            })
            .await;
        if let Err(error) = self
            .client
            .restore_backup(uuid, tracking_id, adapter, truncate, download_url, None)
            .await
        {
            self.shim.untrack_restore(tracking_id).await;
            return Err(domain_error(&error));
        }

        let outcome = tokio::time::timeout(RESTORE_TIMEOUT, subscription.wait()).await;
        self.shim.untrack_restore(tracking_id).await;
        match outcome {
            Ok(Some(true)) => Ok(()),
            Ok(Some(false)) => Err(DomainError::unavailable("wings reported a failed restore")),
            Ok(None) => Err(DomainError::unavailable(
                "wings stopped reporting the restore",
            )),
            Err(_) => Err(DomainError::unavailable(
                "wings did not report the restore in time",
            )),
        }
    }

    /// Archive a game server's files into an extension backup store.
    async fn create_extension_backup(
        &self,
        id: &ExternalId,
        request: CreateBackupRequest,
        mut progress: Box<dyn BackupProgressSink>,
    ) -> Result<BackupArchive, DomainError> {
        let uuid = uuid_of(id);
        let location = if request.store.location().trim().is_empty() {
            format!("{uuid}/{}.tar.gz", request.backup_id)
        } else {
            request.store.location().to_owned()
        };
        let adapter = self.backup_stores.open(&request.store)?;
        progress.step("archiving the server files", Some(30)).await;
        let root = self.server_root(id);
        let mut entries = Vec::new();
        archive_tree(&root, TRANSFER_DATA_PREFIX, &mut entries)
            .map_err(|error| transfer_error(&error))?;
        if !request.configuration.is_empty() {
            entries.push(ArchiveEntry::File {
                path: "leaf-configuration.json".to_owned(),
                mode: "644".to_owned(),
                modified_at_unix_ms: 0,
                content: request.configuration.clone(),
            });
        }
        let archive = build_archive(&entries, true).map_err(|error| transfer_error(&error))?;
        let mut checksum = String::with_capacity(64);
        for byte in Sha256::digest(&archive) {
            use std::fmt::Write as _;
            let _ = write!(checksum, "{byte:02x}");
        }
        let size_bytes = u64::try_from(archive.len()).unwrap_or(u64::MAX);
        adapter.put(&location, &archive).await?;
        progress.step("the backup completed", Some(100)).await;
        Ok(BackupArchive {
            backup_id: request.backup_id,
            status: BackupStatus::Successful,
            size_bytes,
            checksum,
            location,
            completed_at_unix_ms: now_unix_ms(),
        })
    }

    /// Restore a game server's files from an extension backup store.
    async fn restore_extension_backup(
        &self,
        id: &ExternalId,
        request: RestoreBackupRequest,
    ) -> Result<(), DomainError> {
        let location = request.store.require_location()?;
        let adapter = self.backup_stores.open(&request.store)?;
        let archive = adapter.get(location).await?;
        let entries = read_archive(&archive).map_err(|error| transfer_error(&error))?;
        let (_, files) = split_transfer_archive(entries)?;
        let root = self.server_root(id);
        extract_entries(&root, &files, request.truncate).map_err(|error| transfer_error(&error))
    }
}

/// The Wings backup adapter for a store schema.
fn backup_adapter(schema: &str) -> Result<&'static str, DomainError> {
    match schema {
        STORE_NODE_LOCAL => Ok("wings"),
        STORE_S3 => Ok("s3"),
        other => Err(DomainError::unsupported(format!(
            "backup store schema `{other}`"
        ))),
    }
}

/// The current time in milliseconds since the Unix epoch.
fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

#[async_trait]
impl MediaProvider for WingsProvider {
    fn supports_media(&self) -> bool {
        false
    }

    async fn list_media(&self, _kind: MediaKind) -> Result<Vec<MediaEntry>, DomainError> {
        Err(DomainError::unsupported("media"))
    }

    async fn download_media(
        &self,
        _request: MediaDownload,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("media download"))
    }

    async fn delete_media(&self, _kind: MediaKind, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("media delete"))
    }
}

#[async_trait]
impl StorageProvider for WingsProvider {
    fn supports_storage(&self) -> bool {
        false
    }

    async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn create_volume(
        &self,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn delete_volume(&self, _pool: &str, _name: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn resize_volume(
        &self,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn resize_disk(
        &self,
        _id: &ExternalId,
        _disk: &str,
        _size_gb: u64,
        _resize_filesystem: bool,
    ) -> Result<DiskResizeResult, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn list_orphaned_disks(&self) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn remove_orphaned_disk(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn list_smart(&self) -> Result<Vec<SmartDiskInfo>, DomainError> {
        Err(DomainError::unsupported("storage"))
    }

    async fn list_raid(&self) -> Result<Vec<RaidArrayInfo>, DomainError> {
        Err(DomainError::unsupported("storage"))
    }
}

#[async_trait]
impl LifecycleProvider for WingsProvider {
    fn supports_lifecycle(&self) -> bool {
        true
    }

    async fn rebuild(
        &self,
        id: &ExternalId,
        request: RebuildRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        let skip_scripts = self
            .servers()
            .get(uuid)
            .and_then(|state| state.spec.extras().get("skip_install_scripts"))
            .is_some_and(|value| value == "true");
        if let Some(hostname) = request.hostname {
            self.update_settings(uuid, |settings| {
                settings["meta"]["name"] = Value::String(hostname);
            });
        }
        if skip_scripts {
            progress
                .step("install scripts are skipped", Some(100))
                .await;
            return Ok(());
        }
        progress.step("reinstalling the server", Some(30)).await;
        self.client
            .reinstall(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        if let Some(state) = self.servers().get_mut(uuid) {
            state.install_logs.push_str("install script ran\n");
        }
        progress.step("reinstalled", Some(100)).await;
        Ok(())
    }

    async fn clone(
        &self,
        _id: &ExternalId,
        _request: CloneRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("clone"))
    }

    async fn resize(
        &self,
        id: &ExternalId,
        request: ResizeRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        let spec = {
            let servers = self.servers();
            let Some(state) = servers.get(uuid) else {
                return Err(DomainError::not_found("instance"));
            };
            InstanceSpec::new(
                InstanceKind::Game,
                request.cores,
                request.memory_mb,
                request.disk_gb,
                state.spec.image(),
                state.spec.extras().clone(),
            )?
        };

        progress.step("applying resources", Some(40)).await;
        let record = record_for(uuid, &spec);
        self.shim.put(record.clone());
        if let Some(state) = self.servers().get_mut(uuid) {
            state.spec = spec;
            state.record = record;
        }
        self.save_state();
        self.client
            .sync(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        progress.step("resized", Some(100)).await;
        Ok(())
    }

    async fn migrate(
        &self,
        _id: &ExternalId,
        _request: MigrateRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("migrate"))
    }

    async fn migrate_disk(
        &self,
        _id: &ExternalId,
        _request: MigrateDiskRequest,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("disk migrate"))
    }

    async fn set_hostname(&self, id: &ExternalId, hostname: &str) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        if !self.servers().contains_key(uuid) {
            return Err(DomainError::not_found("instance"));
        }
        self.update_settings(uuid, |settings| {
            settings["meta"]["name"] = Value::String(hostname.to_owned());
        });
        self.client
            .sync(uuid)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn set_root_password(
        &self,
        _id: &ExternalId,
        _password: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("root password"))
    }

    async fn update_config(
        &self,
        id: &ExternalId,
        config: InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        let (existing_record, existing_spec, existing_logs) = {
            let servers = self.servers();
            match servers.get(uuid) {
                Some(state) => (
                    Some(state.record.clone()),
                    Some(state.spec.clone()),
                    state.install_logs.clone(),
                ),
                None => (None, None, String::new()),
            }
        };
        let extras = if config.extras.is_empty() {
            existing_spec
                .as_ref()
                .map_or_default(|spec| spec.extras().clone())
        } else {
            config.extras.clone()
        };
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            config.cores,
            config.memory_mb,
            config.disk_gb,
            config.image.clone(),
            extras,
        )?;
        let suspended = existing_record
            .as_ref()
            .and_then(|record| record.settings().get("suspended"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let record = record_for_config(uuid, &spec, &config, suspended);
        if existing_record.as_ref() == Some(&record) {
            return Ok(());
        }
        self.shim.put(record.clone());
        self.servers().insert(
            uuid.to_owned(),
            ServerState {
                spec,
                record,
                install_logs: existing_logs,
            },
        );
        self.save_state();
        self.client
            .sync(uuid)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn run_install_script(
        &self,
        id: &ExternalId,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        let skip_scripts = {
            let servers = self.servers();
            let Some(state) = servers.get(uuid) else {
                return Err(DomainError::not_found("instance"));
            };
            state
                .spec
                .extras()
                .get("skip_install_scripts")
                .is_some_and(|value| value == "true")
        };
        if skip_scripts {
            progress
                .step("install scripts are skipped", Some(100))
                .await;
            return Ok(());
        }
        progress.step("running the install script", Some(30)).await;
        self.client
            .reinstall(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
        if let Some(state) = self.servers().get_mut(uuid) {
            state.install_logs.push_str("install script ran\n");
        }
        self.save_state();
        progress.step("installed", Some(100)).await;
        Ok(())
    }

    async fn set_suspended(&self, id: &ExternalId, suspended: bool) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        if !self.servers().contains_key(uuid) {
            return Err(DomainError::not_found("instance"));
        }
        self.update_settings(uuid, |settings| {
            settings["suspended"] = Value::Bool(suspended);
        });
        self.client
            .sync(uuid)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn install_logs(&self, id: &ExternalId) -> Result<String, DomainError> {
        self.servers()
            .get(uuid_of(id))
            .map(|state| state.install_logs.clone())
            .ok_or_else(|| DomainError::not_found("instance"))
    }
}

#[async_trait]
impl TransferProvider for WingsProvider {
    fn supports_transfers(&self) -> bool {
        true
    }

    async fn export_instance(
        &self,
        id: &ExternalId,
        _request: ExportRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        let uuid = uuid_of(id);
        let (spec, record) = {
            let servers = self.servers();
            let state = servers
                .get(uuid)
                .ok_or_else(|| DomainError::not_found("instance"))?;
            (state.spec.clone(), state.record.clone())
        };
        progress.step("archiving the server files", Some(30)).await;
        let root = self.server_root(id);
        let mut entries = Vec::new();
        archive_tree(&root, TRANSFER_DATA_PREFIX, &mut entries)
            .map_err(|error| transfer_error(&error))?;
        let metadata = transfer_metadata(&spec, &record);
        entries.push(ArchiveEntry::File {
            path: TRANSFER_METADATA.to_owned(),
            mode: "644".to_owned(),
            modified_at_unix_ms: 0,
            content: serde_json::to_vec(&metadata)
                .map_err(|error| DomainError::unavailable(error.to_string()))?,
        });
        let archive = build_archive(&entries, true).map_err(|error| transfer_error(&error))?;
        progress.step("exported", Some(100)).await;
        Ok(archive)
    }

    async fn import_instance(
        &self,
        id: &ExternalId,
        _request: ImportRequest,
        archive: &[u8],
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let uuid = uuid_of(id);
        progress
            .step("reading the exported archive", Some(20))
            .await;
        let entries = read_archive(archive).map_err(|error| transfer_error(&error))?;
        let (metadata, files) = split_transfer_archive(entries)?;
        let metadata = metadata
            .ok_or_else(|| DomainError::validation("archive", "missing transfer metadata"))?;
        let (spec, record) = parse_transfer_metadata(uuid, &metadata)?;
        progress.step("restoring the server files", Some(50)).await;
        let root = self.server_root(id);
        extract_entries(&root, &files, true).map_err(|error| transfer_error(&error))?;
        self.shim.put(record.clone());
        progress
            .step("registering the server with wings", Some(80))
            .await;
        if let Err(error) = self.client.create(uuid, false).await {
            self.shim.remove(uuid);
            return Err(domain_error(&error));
        }
        self.servers().insert(
            uuid.to_owned(),
            ServerState {
                spec,
                record,
                install_logs: String::new(),
            },
        );
        self.save_state();
        progress.step("imported", Some(100)).await;
        Ok(())
    }
}

#[async_trait]
impl NetworkProvider for WingsProvider {
    fn supports_network(&self) -> bool {
        true
    }

    async fn apply_firewall(
        &self,
        _id: &ExternalId,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall apply"))
    }

    async fn remove_firewall(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall remove"))
    }

    async fn configure_vpc_subnet(&self, _config: &VpcSubnetConfig) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc subnet"))
    }

    async fn configure_vpc_tunnel(&self, _config: &VpcTunnelConfig) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc tunnel"))
    }

    async fn rebuild_dhcp(&self, _network: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("dhcp rebuild"))
    }

    async fn bandwidth_usage(&self, id: &ExternalId) -> Result<BandwidthUsage, DomainError> {
        let server = self
            .client
            .server(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;
        Ok(BandwidthUsage {
            rx_bytes: server.utilization.network.rx_bytes,
            tx_bytes: server.utilization.network.tx_bytes,
        })
    }

    async fn apply_speed_caps(
        &self,
        _id: &ExternalId,
        _upload_kbps: u64,
        _download_kbps: u64,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("speed caps"))
    }
}

#[async_trait]
impl ConsoleProvider for WingsProvider {
    fn supports_vnc(&self) -> bool {
        false
    }

    async fn open_vnc(&self, _id: &ExternalId, _keymap: &str) -> Result<VncSession, DomainError> {
        Err(DomainError::unsupported("vnc"))
    }

    async fn set_vnc_password(&self, _id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vnc password"))
    }
}

#[async_trait]
impl PassthroughProvider for WingsProvider {
    fn supports_passthrough(&self) -> bool {
        false
    }

    async fn list_passthrough_devices(&self) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        Err(DomainError::unsupported("passthrough devices"))
    }

    async fn attach_passthrough_device(
        &self,
        _id: &ExternalId,
        _device_id: &ExternalId,
        _kind: PassthroughKind,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough attach"))
    }

    async fn detach_passthrough_device(
        &self,
        _id: &ExternalId,
        _device_id: &ExternalId,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough detach"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::{WingsSink, WingsSocket, WingsStream, WingsTransport};
    use agent_core::provider::RecordingSink;

    /// What the fake fork remembers about the servers it holds.
    #[derive(Default)]
    struct ForkState {
        servers: BTreeMap<String, String>,
        backups: BTreeMap<String, Value>,
        last_backup: Option<Value>,
        last_restore: Option<Value>,
        reinstalls: u32,
        syncs: u32,
    }

    /// A transport that mimics the fork's HTTP and websocket surface.
    #[derive(Clone, Default)]
    struct FakeFork {
        state: Arc<Mutex<ForkState>>,
        shim: Option<Shim>,
        port_bindings: Arc<AtomicBool>,
    }

    impl FakeFork {
        fn with_shim(shim: Shim) -> Self {
            Self {
                state: Arc::new(Mutex::new(ForkState::default())),
                shim: Some(shim),
                port_bindings: Arc::new(AtomicBool::new(false)),
            }
        }

        fn with_port_bindings(mut self, bindings: Arc<AtomicBool>) -> Self {
            self.port_bindings = bindings;
            self
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, ForkState> {
            self.state.lock().expect("not poisoned")
        }
    }

    #[async_trait]
    impl WingsTransport for FakeFork {
        #[expect(
            clippy::too_many_lines,
            reason = "the fake fork answers every route the provider calls in one place"
        )]
        async fn request(
            &self,
            method: &str,
            path: &str,
            body: Option<&str>,
        ) -> Result<String, WingsError> {
            match (method, path) {
                ("POST", "/api/servers") => {
                    let parsed: Value = serde_json::from_str(body.unwrap_or("{}"))
                        .map_err(|error| WingsError::Transport(error.to_string()))?;
                    let uuid = parsed["uuid"].as_str().unwrap_or_default().to_owned();
                    let state_name = if parsed["start_on_completion"] == true {
                        "running"
                    } else {
                        "offline"
                    };
                    self.lock().servers.insert(uuid, state_name.to_owned());
                    Ok("{}".to_owned())
                }
                ("POST", path)
                    if path.ends_with("/backup") && path.starts_with("/api/servers/") =>
                {
                    let uuid = path
                        .trim_start_matches("/api/servers/")
                        .trim_end_matches("/backup");
                    let parsed: Value = serde_json::from_str(body.unwrap_or("{}"))
                        .map_err(|error| WingsError::Transport(error.to_string()))?;
                    let backup_id = parsed["uuid"].as_str().unwrap_or_default().to_owned();
                    let adapter = parsed["adapter"].as_str().unwrap_or_default().to_owned();
                    {
                        let mut state = self.lock();
                        if !state.servers.contains_key(uuid) {
                            return Err(WingsError::Refused {
                                status: 404,
                                detail: "not found".to_owned(),
                            });
                        }
                        state.backups.insert(backup_id.clone(), parsed.clone());
                        state.last_backup = Some(parsed);
                    }
                    if let Some(shim) = &self.shim {
                        let report = if adapter == "s3" {
                            let upload = shim
                                .backup_upload_parts(&backup_id, 1024)
                                .await
                                .map_err(|error| WingsError::Transport(error.to_string()))?;
                            let parts = upload
                                .parts
                                .iter()
                                .enumerate()
                                .map(|(index, _)| wings_shim::BackupPart {
                                    etag: format!("\"etag-{}\"", index + 1),
                                    part_number: u32::try_from(index + 1).unwrap_or(1),
                                })
                                .collect();
                            wings_shim::BackupReport {
                                checksum: "abc".to_owned(),
                                checksum_type: "sha1".to_owned(),
                                size: 1024,
                                successful: true,
                                parts,
                            }
                        } else {
                            wings_shim::BackupReport {
                                checksum: "abc".to_owned(),
                                checksum_type: "sha1".to_owned(),
                                size: 1024,
                                successful: true,
                                parts: Vec::new(),
                            }
                        };
                        shim.report_backup(&backup_id, report)
                            .await
                            .map_err(|error| WingsError::Transport(error.to_string()))?;
                    }
                    Ok("{}".to_owned())
                }
                ("POST", path) if path.ends_with("/restore") && path.contains("/backup/") => {
                    let rest = path.trim_start_matches("/api/servers/");
                    let (uuid, backup_part) = rest
                        .split_once("/backup/")
                        .ok_or_else(|| WingsError::Transport(format!("bad restore path {path}")))?;
                    let backup_id = backup_part.trim_end_matches("/restore").to_owned();
                    let parsed: Value = serde_json::from_str(body.unwrap_or("{}"))
                        .map_err(|error| WingsError::Transport(error.to_string()))?;
                    {
                        let mut state = self.lock();
                        if !state.servers.contains_key(uuid) {
                            return Err(WingsError::Refused {
                                status: 404,
                                detail: "not found".to_owned(),
                            });
                        }
                        state.last_restore = Some(parsed);
                    }
                    if let Some(shim) = &self.shim {
                        shim.report_restore(&backup_id, true)
                            .await
                            .map_err(|error| WingsError::Transport(error.to_string()))?;
                    }
                    Ok("{}".to_owned())
                }
                ("DELETE", path) if path.contains("/backup/") => {
                    let rest = path.trim_start_matches("/api/servers/");
                    let (uuid, backup_id) = rest
                        .split_once("/backup/")
                        .ok_or_else(|| WingsError::Transport(format!("bad delete path {path}")))?;
                    let mut state = self.lock();
                    if !state.servers.contains_key(uuid)
                        || state.backups.remove(backup_id).is_none()
                    {
                        return Err(WingsError::Refused {
                            status: 404,
                            detail: "not found".to_owned(),
                        });
                    }
                    Ok(String::new())
                }
                ("DELETE", path) if path.starts_with("/api/servers/") => {
                    let uuid = path.trim_start_matches("/api/servers/");
                    if self.lock().servers.remove(uuid).is_some() {
                        Ok(String::new())
                    } else {
                        Err(WingsError::Refused {
                            status: 404,
                            detail: "not found".to_owned(),
                        })
                    }
                }
                ("POST", path) if path.ends_with("/power") => {
                    let uuid = path
                        .trim_start_matches("/api/servers/")
                        .trim_end_matches("/power");
                    let parsed: Value = serde_json::from_str(body.unwrap_or("{}"))
                        .map_err(|error| WingsError::Transport(error.to_string()))?;
                    let action = parsed["action"].as_str().unwrap_or_default();
                    let mut state = self.lock();
                    let Some(current) = state.servers.get_mut(uuid) else {
                        return Err(WingsError::Refused {
                            status: 404,
                            detail: "not found".to_owned(),
                        });
                    };
                    *current = match action {
                        "start" | "restart" => {
                            self.port_bindings.store(false, Ordering::SeqCst);
                            "running".to_owned()
                        }
                        _ => "offline".to_owned(),
                    };
                    Ok("{}".to_owned())
                }
                ("POST", path) if path.ends_with("/reinstall") => {
                    self.lock().reinstalls += 1;
                    Ok("{}".to_owned())
                }
                ("POST", path) if path.ends_with("/sync") => {
                    self.lock().syncs += 1;
                    Ok("{}".to_owned())
                }
                ("GET", "/api/servers") => {
                    let state = self.lock();
                    let list: Vec<Value> = state
                        .servers
                        .iter()
                        .map(|(uuid, current)| {
                            json!({
                                "state": current,
                                "is_suspended": false,
                                "utilization": {
                                    "cpu_absolute": 10.0,
                                    "memory_bytes": 1_048_576,
                                    "memory_limit_bytes": 536_870_912,
                                    "disk_bytes": 1_073_741_824,
                                    "uptime": 120_000,
                                    "network": { "rx_bytes": 100, "tx_bytes": 200 },
                                },
                                "configuration": {
                                    "uuid": uuid,
                                    "build": { "memory_limit": 512 },
                                    "container": { "image": "pelican:vanilla" },
                                },
                            })
                        })
                        .collect();
                    Ok(Value::Array(list).to_string())
                }
                ("GET", path) if path.starts_with("/api/servers/") => {
                    let uuid = path.trim_start_matches("/api/servers/");
                    let state = self.lock();
                    let Some(current) = state.servers.get(uuid) else {
                        return Err(WingsError::Refused {
                            status: 404,
                            detail: "not found".to_owned(),
                        });
                    };
                    Ok(json!({
                        "state": current,
                        "is_suspended": false,
                        "utilization": {
                            "cpu_absolute": 10.0,
                            "memory_bytes": 1_048_576,
                            "memory_limit_bytes": 536_870_912,
                            "disk_bytes": 1_073_741_824,
                            "network": { "rx_bytes": 100, "tx_bytes": 200 },
                        },
                        "configuration": {
                            "uuid": uuid,
                            "build": { "memory_limit": 512 },
                        },
                    })
                    .to_string())
                }
                _ => Err(WingsError::Transport(format!(
                    "no answer for {method} {path}"
                ))),
            }
        }

        async fn connect_websocket(&self, _uuid: &str) -> Result<Box<dyn WingsSocket>, WingsError> {
            Ok(Box::new(FakeSocket::default()))
        }
    }

    /// A fake S3 endpoint that answers multipart upload calls.
    #[derive(Default)]
    struct FakeS3 {
        requests: Mutex<Vec<agent_core::S3Request>>,
    }

    #[async_trait]
    impl agent_core::S3Transport for FakeS3 {
        async fn send(
            &self,
            request: agent_core::S3Request,
        ) -> Result<agent_core::S3Response, String> {
            let uploads = request.method == "POST" && request.url.contains("uploads=");
            self.requests.lock().expect("not poisoned").push(request);
            if uploads {
                return Ok(agent_core::S3Response {
                    status: 200,
                    body: b"<InitiateMultipartUploadResult><UploadId>upload-9</UploadId></InitiateMultipartUploadResult>"
                        .to_vec(),
                });
            }
            Ok(agent_core::S3Response {
                status: 200,
                body: Vec::new(),
            })
        }
    }

    /// The frames shared between the two halves of the fake console socket.
    #[derive(Clone, Default)]
    struct FakeWire {
        outgoing: Arc<Mutex<VecDeque<String>>>,
        notify: Arc<tokio::sync::Notify>,
    }

    impl FakeWire {
        fn push(&self, text: String) {
            self.outgoing.lock().expect("not poisoned").push_back(text);
            self.notify.notify_one();
        }

        async fn recv(&self) -> Option<String> {
            loop {
                if let Some(text) = self.outgoing.lock().expect("not poisoned").pop_front() {
                    return Some(text);
                }
                self.notify.notified().await;
            }
        }
    }

    /// A fake console socket that authenticates and echoes commands as output.
    #[derive(Clone, Default)]
    struct FakeSocket {
        wire: FakeWire,
    }

    #[async_trait]
    impl WingsSocket for FakeSocket {
        async fn send(&mut self, text: String) -> Result<(), WingsError> {
            handle_send(&self.wire, &text);
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<String>, WingsError> {
            Ok(self.wire.recv().await)
        }

        fn split(self: Box<Self>) -> (Box<dyn WingsSink>, Box<dyn WingsStream>) {
            (
                Box::new(FakeSocket {
                    wire: self.wire.clone(),
                }),
                Box::new(FakeSocket { wire: self.wire }),
            )
        }
    }

    fn handle_send(wire: &FakeWire, text: &str) {
        let Ok(event) = serde_json::from_str::<Value>(text) else {
            return;
        };
        if event["event"] == "auth" {
            wire.push(r#"{"event":"auth success"}"#.to_owned());
        } else if event["event"] == "send command" {
            let command = event["args"][0].as_str().unwrap_or_default();
            wire.push(json!({ "event": "console output", "args": [command] }).to_string());
        }
    }

    #[async_trait]
    impl WingsSink for FakeSocket {
        async fn send(&mut self, text: String) -> Result<(), WingsError> {
            handle_send(&self.wire, &text);
            Ok(())
        }
    }

    #[async_trait]
    impl WingsStream for FakeSocket {
        async fn recv(&mut self) -> Result<Option<String>, WingsError> {
            Ok(self.wire.recv().await)
        }
    }

    fn temp_directory(label: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("leaf-wings-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).expect("the test directory is created");
        directory
    }

    fn provider_with_directory(fake: FakeFork, directory: PathBuf) -> WingsProvider {
        let transport: Arc<dyn WingsTransport> = Arc::new(fake);
        let client = WingsClient::new(transport);
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        WingsProvider::new(client, shim).with_data_directory(directory)
    }

    fn provider(fake: FakeFork) -> WingsProvider {
        let transport: Arc<dyn WingsTransport> = Arc::new(fake);
        let client = WingsClient::new(transport);
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        WingsProvider::new(client, shim)
    }

    #[cfg(unix)]
    struct FakeFetcher;

    #[cfg(unix)]
    #[async_trait]
    impl UrlFetcher for FakeFetcher {
        async fn fetch(&self, url: &str, _header: &str) -> Result<Vec<u8>, String> {
            Ok(format!("pulled from {url}").into_bytes())
        }
    }

    #[tokio::test]
    async fn create_publishes_the_configuration_to_the_shim() {
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let transport: Arc<dyn WingsTransport> = Arc::new(FakeFork::default());
        let directory = temp_directory("create");
        let provider = WingsProvider::new(WingsClient::new(transport), shim.clone())
            .with_data_directory(directory.clone());
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::new(),
        )
        .expect("a valid spec");

        let id = provider
            .create(
                spec,
                Box::new(agent_core::provider::RecordingSink::default()),
            )
            .await
            .expect("the provider mints an id");

        assert_eq!(
            provider.status(&id).await.expect("created"),
            InstanceState::Running
        );
        let record = shim.state_of(id.as_str()).expect("published");
        assert_eq!(record, InstanceState::Stopped);
        assert!(
            directory.join(id.as_str()).is_dir(),
            "the server base directory is created"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn stats_measure_each_servers_own_directory() {
        let directory = temp_directory("disk");
        let provider = provider_with_directory(FakeFork::default(), directory.clone());
        let spec = || {
            InstanceSpec::new(
                InstanceKind::Game,
                1,
                512,
                5,
                "pelican:vanilla",
                BTreeMap::new(),
            )
            .expect("a valid spec")
        };
        let first = provider
            .create(
                spec(),
                Box::new(agent_core::provider::RecordingSink::default()),
            )
            .await
            .expect("the first server");
        let second = provider
            .create(
                spec(),
                Box::new(agent_core::provider::RecordingSink::default()),
            )
            .await
            .expect("the second server");
        let first_root = directory.join(first.as_str());
        let second_root = directory.join(second.as_str());
        std::fs::create_dir_all(first_root.join("world")).expect("the first world");
        std::fs::write(first_root.join("server.jar"), vec![0_u8; 1_000]).expect("the first jar");
        std::fs::write(first_root.join("world/level.dat"), vec![0_u8; 500])
            .expect("the first world file");
        std::fs::write(second_root.join("server.jar"), vec![0_u8; 2_500]).expect("the second jar");

        let first_stats = provider.stats(&first).await.expect("the first stats");
        let second_stats = provider.stats(&second).await.expect("the second stats");

        assert_eq!(first_stats.disk_used_bytes, 1_500);
        assert_eq!(second_stats.disk_used_bytes, 2_500);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn the_contract_holds_over_the_fake_fork() {
        let directory = temp_directory("contract");
        let provider = provider_with_directory(FakeFork::default(), directory.clone());

        agent_core::provider::run_contract(
            move || -> Arc<dyn InstanceProvider> { Arc::new(Clone::clone(&provider)) },
            InstanceKind::Game,
        )
        .await;
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_file_contract_holds_over_the_server_directory() {
        let directory = temp_directory("file-contract");
        let provider = provider_with_directory(FakeFork::default(), directory.clone())
            .with_url_fetcher(Arc::new(FakeFetcher));

        agent_core::files::run_file_contract(
            move || {
                let instance: Arc<dyn InstanceProvider> = Arc::new(Clone::clone(&provider));
                let files: Arc<dyn agent_core::files::FileProvider> =
                    Arc::new(Clone::clone(&provider));
                (instance, files)
            },
            InstanceKind::Game,
        )
        .await;
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn game_servers_report_bandwidth_counters() {
        let fake = FakeFork::default();
        fake.state
            .lock()
            .expect("not poisoned")
            .servers
            .insert("b1".to_owned(), "running".to_owned());
        let provider = provider(fake);
        let id = ExternalId::new("b1");

        let usage = provider.bandwidth_usage(&id).await.expect("usage");

        assert_eq!(usage.rx_bytes, 100);
        assert_eq!(usage.tx_bytes, 200);
    }

    #[tokio::test]
    async fn unsupported_capabilities_are_refused_explicitly() {
        let provider = provider(FakeFork::default());
        let id = ExternalId::new("b1");

        let error = LifecycleProvider::clone(
            &provider,
            &id,
            CloneRequest {
                name: "copy".to_owned(),
                snapshot: false,
                include_disks: true,
                target_node: None,
            },
            Box::new(agent_core::provider::RecordingSink::default()),
        )
        .await
        .expect_err("wings does not clone");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");

        let error = provider
            .apply_speed_caps(&id, 100, 100)
            .await
            .expect_err("wings does not cap speed");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlink_leaving_the_server_root_is_refused() {
        use agent_core::files::{FileError, FileProvider, RootPath};

        let directory = temp_directory("escape");
        let server = directory.join("escape-server");
        std::fs::create_dir_all(&server).expect("the server directory is created");
        std::fs::write(directory.join("outside.txt"), b"secret").expect("the outside file");
        std::os::unix::fs::symlink("../outside.txt", server.join("link"))
            .expect("the escaping link");
        let provider = provider_with_directory(FakeFork::default(), directory.clone());
        let id = ExternalId::new("escape-server");
        let link = RootPath::parse("/link").expect("a valid path");

        let error = provider
            .read_file(&id, &link, 1024)
            .await
            .expect_err("the escaping link is refused");
        assert!(matches!(error, FileError::InvalidPath(_)), "{error}");

        let error = provider
            .write_file(&id, &link, b"overwrite")
            .await
            .expect_err("writing through the escaping link is refused");
        assert!(matches!(error, FileError::InvalidPath(_)), "{error}");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn the_backup_contract_holds_over_the_fake_fork() {
        let directory = temp_directory("backup-contract");
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let fake = FakeFork::with_shim(shim.clone());
        let transport: Arc<dyn WingsTransport> = Arc::new(fake);
        let provider = WingsProvider::new(WingsClient::new(transport), shim)
            .with_data_directory(directory.clone());

        agent_core::backups::run_backup_contract(
            move || {
                let instance: Arc<dyn InstanceProvider> = Arc::new(Clone::clone(&provider));
                let backups: Arc<dyn agent_core::BackupProvider> =
                    Arc::new(Clone::clone(&provider));
                (instance, backups)
            },
            InstanceKind::Game,
        )
        .await;
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the scenario covers S3 create, recorded restore, direct key restore, and URL restore against the fake fork"
    )]
    #[tokio::test]
    async fn s3_backups_use_presigned_parts_and_restore_urls() {
        let directory = temp_directory("s3-backup");
        let s3 = Arc::new(FakeS3::default());
        let shim =
            Shim::new(wings_shim::Credentials::new("id", "token")).with_s3_transport(s3.clone());
        let fake = FakeFork::with_shim(shim.clone());
        let transport: Arc<dyn WingsTransport> = Arc::new(fake.clone());
        let provider = WingsProvider::new(WingsClient::new(transport), shim)
            .with_data_directory(directory.clone());
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::new(),
        )
        .expect("a valid spec");
        let id = provider
            .create(
                spec,
                Box::new(agent_core::provider::RecordingSink::default()),
            )
            .await
            .expect("the server is created");

        let configuration = || {
            BTreeMap::from([
                ("endpoint".to_owned(), "http://127.0.0.1:9000".to_owned()),
                ("bucket".to_owned(), "leaf-backups".to_owned()),
                ("access_key".to_owned(), "AKIAEXAMPLE".to_owned()),
                ("secret_key".to_owned(), "secret-key".to_owned()),
            ])
        };
        let store = agent_core::BackupStore::new(STORE_S3, configuration(), "").expect("a store");
        let archive = agent_core::BackupProvider::create_backup(
            &provider,
            &id,
            CreateBackupRequest {
                backup_id: "backup-1".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: vec!["*.log".to_owned()],
                include_configuration: true,
                configuration: br#"{"name":"server"}"#.to_vec(),
                store,
            },
            Box::new(agent_core::backups::RecordingBackupSink::default()),
        )
        .await
        .expect("the backup runs");
        assert_eq!(archive.status, BackupStatus::Successful);
        assert_eq!(archive.size_bytes, 1024);
        assert_eq!(archive.checksum, "abc");
        assert!(archive.location.contains("backup-1"));
        assert!(
            s3.requests
                .lock()
                .expect("not poisoned")
                .iter()
                .any(|request| request.url.contains("uploads="))
        );
        {
            let state = fake.state.lock().expect("not poisoned");
            let sent = state.last_backup.as_ref().expect("a backup request");
            assert_eq!(sent["adapter"], "s3");
            assert_eq!(sent["pelican_config"]["name"], "server");
        }

        let restore_store =
            agent_core::BackupStore::new(STORE_S3, configuration(), archive.location.clone())
                .expect("a store");
        agent_core::BackupProvider::restore_backup(
            &provider,
            &id,
            RestoreBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: restore_store.clone(),
                truncate: true,
            },
        )
        .await
        .expect("the restore runs");
        {
            let state = fake.state.lock().expect("not poisoned");
            let sent = state.last_restore.as_ref().expect("a restore request");
            assert_eq!(sent["adapter"], "s3");
            assert_eq!(sent["truncate_directory"], true);
            let url = sent["download_url"].as_str().expect("a download URL");
            assert!(url.starts_with("http://127.0.0.1:9000/leaf-backups/"));
            assert!(url.contains("X-Amz-Signature="));
        }

        agent_core::BackupProvider::restore_backup(
            &provider,
            &id,
            RestoreBackupRequest {
                backup_id: String::new(),
                store: restore_store,
                truncate: true,
            },
        )
        .await
        .expect("a direct key restore runs");
        {
            let state = fake.state.lock().expect("not poisoned");
            let sent = state.last_restore.as_ref().expect("a restore request");
            assert_eq!(sent["adapter"], "s3");
            let url = sent["download_url"].as_str().expect("a download URL");
            assert!(url.starts_with("http://127.0.0.1:9000/leaf-backups/"));
        }

        agent_core::BackupProvider::restore_backup_from_url(
            &provider,
            &id,
            "https://example.com/a.tar.gz",
            false,
        )
        .await
        .expect("a URL restore runs");
        {
            let state = fake.state.lock().expect("not poisoned");
            let sent = state.last_restore.as_ref().expect("a restore request");
            assert_eq!(sent["adapter"], "s3");
            assert_eq!(sent["download_url"], "https://example.com/a.tar.gz");
            assert_eq!(sent["truncate_directory"], false);
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    fn game_spec(extras: BTreeMap<String, String>) -> InstanceSpec {
        InstanceSpec::new(InstanceKind::Game, 1, 512, 5, "pelican:vanilla", extras)
            .expect("a valid spec")
    }

    #[tokio::test]
    async fn skip_install_scripts_are_reflected_and_skipped() {
        let directory = temp_directory("skip-install");
        let fake = FakeFork::default();
        let provider = provider_with_directory(fake.clone(), directory.clone());
        let extras = BTreeMap::from([("skip_install_scripts".to_owned(), "true".to_owned())]);
        let id = provider
            .create(game_spec(extras), Box::new(RecordingSink::default()))
            .await
            .expect("created");
        {
            let servers = provider.servers();
            let state = servers.get(id.as_str()).expect("tracked");
            assert_eq!(state.record.runtime.settings["skip_egg_scripts"], true);
        }

        provider
            .run_install_script(&id, Box::new(RecordingSink::default()))
            .await
            .expect("the install is skipped");
        provider
            .rebuild(
                &id,
                RebuildRequest {
                    template: String::new(),
                    root_password: String::new(),
                    hostname: None,
                },
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("the reinstall is skipped");

        assert_eq!(fake.lock().reinstalls, 0);
        assert_eq!(
            provider.install_logs(&id).await.expect("logs"),
            String::new()
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn install_script_runs_and_rebuild_reinstalls() {
        let directory = temp_directory("install-script");
        let fake = FakeFork::default();
        let provider = provider_with_directory(fake.clone(), directory.clone());
        let id = provider
            .create(
                game_spec(BTreeMap::new()),
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("created");

        provider
            .run_install_script(&id, Box::new(RecordingSink::default()))
            .await
            .expect("the install script runs");
        assert_eq!(fake.lock().reinstalls, 1);
        assert!(
            provider
                .install_logs(&id)
                .await
                .expect("logs")
                .contains("install script ran")
        );

        provider
            .rebuild(
                &id,
                RebuildRequest {
                    template: String::new(),
                    root_password: String::new(),
                    hostname: None,
                },
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("the reinstall runs");
        assert_eq!(fake.lock().reinstalls, 2);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn state_and_shim_records_survive_a_provider_restart() {
        let directory = temp_directory("restart");
        let fake = FakeFork::default();
        let first_shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let first = WingsProvider::new(WingsClient::new(Arc::new(fake.clone())), first_shim)
            .with_data_directory(directory.clone());
        let id = first
            .create(
                game_spec(BTreeMap::new()),
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("created");
        drop(first);

        let second_shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let second = WingsProvider::new(WingsClient::new(Arc::new(fake)), second_shim.clone())
            .with_data_directory(directory.clone());

        assert!(
            second_shim.state_of(id.as_str()).is_some(),
            "the restarted shim serves the persisted server record"
        );
        assert_eq!(
            second
                .install_logs(&id)
                .await
                .expect("the state is restored"),
            "",
            "the provider state is restored with the shim record"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn configuration_update_recovers_a_server_after_state_loss() {
        let directory = temp_directory("recover");
        let fake = FakeFork::default();
        fake.state
            .lock()
            .expect("not poisoned")
            .servers
            .insert("rec-1".to_owned(), "offline".to_owned());
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let provider = WingsProvider::new(WingsClient::new(Arc::new(fake.clone())), shim.clone())
            .with_data_directory(directory.clone());
        let config = InstanceConfiguration {
            cores: 2,
            memory_mb: 2048,
            disk_gb: 20,
            image: "pelican:paper".to_owned(),
            environment: BTreeMap::from([("SERVER_MEMORY".to_owned(), "2048".to_owned())]),
            startup: "java -jar paper.jar".to_owned(),
            allocations: vec![agent_core::lifecycle::InstanceAllocation {
                id: "allocation-1".to_owned(),
                ip: "10.0.0.5".to_owned(),
                port: 25565,
                primary: true,
            }],
            mounts: Vec::new(),
            process_configuration:
                r#"{"startup":{"done":["Done"]},"stop":{"type":"command","value":"stop"},"configs":[]}"#
                    .to_owned(),
            extras: BTreeMap::from([
                ("name".to_owned(), "Recovered".to_owned()),
                ("install_image".to_owned(), "installer:alpine".to_owned()),
                ("install_entrypoint".to_owned(), "ash".to_owned()),
                ("install_script".to_owned(), "echo restore\n".to_owned()),
            ]),
        };

        provider
            .update_config(&ExternalId::new("rec-1"), config)
            .await
            .expect("the configuration restores the server");

        assert!(
            shim.state_of("rec-1").is_some(),
            "the shim serves the recovered record"
        );
        {
            let servers = provider.servers();
            let state = servers.get("rec-1").expect("the server is tracked");
            assert_eq!(state.record.runtime.settings["meta"]["name"], "Recovered");
            assert_eq!(state.record.runtime.install.script, "echo restore\n");
        }
        assert_eq!(fake.lock().syncs, 1, "wings is asked to sync the server");
        assert!(
            provider
                .install_logs(&ExternalId::new("rec-1"))
                .await
                .is_ok()
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn configuration_update_applies_resources_and_is_idempotent() {
        let directory = temp_directory("config-update");
        let fake = FakeFork::default();
        let provider = provider_with_directory(fake.clone(), directory.clone());
        let id = provider
            .create(
                game_spec(BTreeMap::new()),
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("created");
        let config = InstanceConfiguration {
            cores: 2,
            memory_mb: 2048,
            disk_gb: 20,
            image: "pelican:paper".to_owned(),
            environment: BTreeMap::from([("SERVER_MEMORY".to_owned(), "2048".to_owned())]),
            startup: "java -jar paper.jar".to_owned(),
            allocations: vec![agent_core::lifecycle::InstanceAllocation {
                id: "allocation-1".to_owned(),
                ip: "10.0.0.5".to_owned(),
                port: 25565,
                primary: true,
            }],
            mounts: vec![agent_core::lifecycle::InstanceMount {
                source: "/srv/data".to_owned(),
                target: "/data".to_owned(),
                read_only: true,
            }],
            process_configuration:
                r#"{"startup":{"done":["Done"]},"stop":{"type":"command","value":"stop"},"configs":[]}"#
                    .to_owned(),
            extras: BTreeMap::new(),
        };

        provider
            .update_config(&id, config.clone())
            .await
            .expect("the configuration applies");
        assert_eq!(fake.lock().syncs, 1);
        {
            let servers = provider.servers();
            let state = servers.get(id.as_str()).expect("tracked");
            assert_eq!(state.record.runtime.settings["build"]["memory_limit"], 2048);
            assert_eq!(
                state.record.runtime.settings["container"]["image"],
                "pelican:paper"
            );
            assert_eq!(
                state.record.runtime.settings["environment"]["SERVER_MEMORY"],
                "2048"
            );
            assert_eq!(
                state.record.runtime.settings["mounts"][0]["target"],
                "/data"
            );
            assert_eq!(
                state.record.runtime.process_configuration["startup"]["done"][0],
                "Done"
            );
            assert_eq!(state.spec.memory_mb(), 2048);
        }

        provider
            .update_config(&id, config)
            .await
            .expect("re-applying the same configuration succeeds");
        assert_eq!(fake.lock().syncs, 1, "the second application is a no-op");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn suspension_updates_the_shim_and_syncs() {
        let directory = temp_directory("suspend");
        let fake = FakeFork::default();
        let provider = provider_with_directory(fake.clone(), directory.clone());
        let id = provider
            .create(
                game_spec(BTreeMap::new()),
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("created");

        provider
            .set_suspended(&id, true)
            .await
            .expect("the instance suspends");
        {
            let servers = provider.servers();
            let state = servers.get(id.as_str()).expect("tracked");
            assert_eq!(state.record.runtime.settings["suspended"], true);
        }
        provider
            .set_suspended(&id, false)
            .await
            .expect("the suspension clears");
        {
            let servers = provider.servers();
            let state = servers.get(id.as_str()).expect("tracked");
            assert_eq!(state.record.runtime.settings["suspended"], false);
        }
        assert_eq!(fake.lock().syncs, 2);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn backup_download_reads_the_archive_from_its_store() {
        let directory = temp_directory("download");
        let archive_directory = directory.join("archives");
        std::fs::create_dir_all(&archive_directory).expect("the archive directory");
        std::fs::write(archive_directory.join("one.tar.gz"), b"archive-bytes")
            .expect("the archive");
        let store = agent_core::BackupStore::new(
            agent_core::STORE_NODE_LOCAL,
            BTreeMap::from([(
                agent_core::NODE_LOCAL_DIRECTORY.to_owned(),
                archive_directory.to_string_lossy().into_owned(),
            )]),
            "one.tar.gz",
        )
        .expect("a valid store");
        let provider = provider(FakeFork::default());

        let bytes = agent_core::BackupProvider::download_backup(
            &provider,
            &ExternalId::new("b1"),
            agent_core::DownloadBackupRequest {
                backup_id: "backup-1".to_owned(),
                store,
            },
        )
        .await
        .expect("the archive downloads");
        assert_eq!(bytes, b"archive-bytes");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn transfer_archives_files_and_configuration_and_imports_on_another_node() {
        let source_directory = temp_directory("transfer-source");
        let target_directory = temp_directory("transfer-target");
        let source = provider_with_directory(FakeFork::default(), source_directory.clone());
        let extras = BTreeMap::from([
            ("uuid".to_owned(), "game-1".to_owned()),
            ("name".to_owned(), "Mine".to_owned()),
            ("port".to_owned(), "25565".to_owned()),
            ("invocation".to_owned(), "java -jar server.jar".to_owned()),
        ]);
        let id = source
            .create(game_spec(extras), Box::new(RecordingSink::default()))
            .await
            .expect("created");
        let world = source.server_root(&id).join("world");
        std::fs::create_dir_all(&world).expect("the world directory");
        std::fs::write(world.join("level.dat"), b"level-bytes").expect("the level file");

        let archive = source
            .export_instance(
                &id,
                ExportRequest {
                    target_node: "node-b".to_owned(),
                    allocations: vec!["alloc-1".to_owned()],
                },
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("the server exports");
        assert_ne!(archive, Vec::<u8>::new());

        let target_fake = FakeFork::default();
        let target = provider_with_directory(target_fake.clone(), target_directory.clone());
        target
            .import_instance(
                &id,
                ImportRequest {
                    source_node: "node-a".to_owned(),
                    target_node: "node-b".to_owned(),
                    allocations: vec!["alloc-1".to_owned()],
                },
                &archive,
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("the archive imports");

        assert_eq!(
            std::fs::read(target.server_root(&id).join("world/level.dat"))
                .expect("the imported file"),
            b"level-bytes"
        );
        {
            let servers = target.servers();
            let state = servers.get(id.as_str()).expect("the server is tracked");
            assert_eq!(state.record.runtime.settings["meta"]["name"], "Mine");
            assert_eq!(
                state.record.runtime.settings["invocation"],
                "java -jar server.jar"
            );
            assert_eq!(
                state.record.runtime.settings["container"]["image"],
                "pelican:vanilla"
            );
            assert_eq!(
                state.record.runtime.settings["environment"]["SERVER_PORT"],
                "25565"
            );
            assert_eq!(state.spec.cores(), 1);
        }
        assert_eq!(
            target_fake
                .lock()
                .servers
                .get(id.as_str())
                .map(String::as_str),
            Some("offline"),
            "the imported server is created stopped"
        );
        let _ = std::fs::remove_dir_all(&source_directory);
        let _ = std::fs::remove_dir_all(&target_directory);
    }

    #[derive(Clone, Default)]
    struct FakeExtensionStore {
        archives: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    }

    #[async_trait]
    impl BackupStoreAdapter for FakeExtensionStore {
        async fn put(&self, location: &str, bytes: &[u8]) -> Result<(), DomainError> {
            self.archives
                .lock()
                .expect("not poisoned")
                .insert(location.to_owned(), bytes.to_vec());
            Ok(())
        }

        async fn get(&self, location: &str) -> Result<Vec<u8>, DomainError> {
            self.archives
                .lock()
                .expect("not poisoned")
                .get(location)
                .cloned()
                .ok_or_else(|| DomainError::not_found("backup"))
        }

        async fn delete(&self, location: &str) -> Result<(), DomainError> {
            self.archives.lock().expect("not poisoned").remove(location);
            Ok(())
        }

        async fn list(&self, prefix: &str) -> Result<Vec<String>, DomainError> {
            Ok(self
                .archives
                .lock()
                .expect("not poisoned")
                .keys()
                .filter(|key| key.starts_with(prefix))
                .cloned()
                .collect())
        }
    }

    #[tokio::test]
    async fn extension_backup_adapter_round_trips_through_the_provider() {
        let directory = temp_directory("extension-backup");
        let adapter = FakeExtensionStore::default();
        let adapter_store = adapter.clone();
        let mut stores = BackupStores::new();
        stores
            .register("backblaze-b2", move |_store| {
                Ok(Arc::new(adapter_store.clone()) as Arc<dyn BackupStoreAdapter>)
            })
            .expect("the extension adapter registers");
        let provider = provider_with_directory(FakeFork::default(), directory.clone())
            .with_backup_stores(stores);
        let id = provider
            .create(
                game_spec(BTreeMap::from([("uuid".to_owned(), "game-ext".to_owned())])),
                Box::new(RecordingSink::default()),
            )
            .await
            .expect("created");
        let root = provider.server_root(&id);
        std::fs::write(root.join("server.properties"), b"level-name=world")
            .expect("the server file");

        let store = agent_core::BackupStore::new(
            "backblaze-b2",
            BTreeMap::from([("bucket".to_owned(), "leaf".to_owned())]),
            "game-ext/one.tar.gz",
        )
        .expect("a valid store");
        let created = agent_core::BackupProvider::create_backup(
            &provider,
            &id,
            agent_core::CreateBackupRequest {
                backup_id: "backup-ext".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: Vec::new(),
                include_configuration: true,
                configuration: br#"{"name":"Mine"}"#.to_vec(),
                store: store.clone(),
            },
            Box::new(agent_core::backups::RecordingBackupSink::default()),
        )
        .await
        .expect("the extension backup is created");
        assert_eq!(created.status, BackupStatus::Successful);
        assert_eq!(
            created.location, "game-ext/one.tar.gz",
            "the backup reports its location"
        );
        assert!(
            adapter
                .archives
                .lock()
                .expect("not poisoned")
                .contains_key("game-ext/one.tar.gz")
        );

        std::fs::write(root.join("server.properties"), b"changed").expect("changed file");
        agent_core::BackupProvider::restore_backup(
            &provider,
            &id,
            agent_core::RestoreBackupRequest {
                backup_id: "backup-ext".to_owned(),
                store: store.clone(),
                truncate: true,
            },
        )
        .await
        .expect("the extension backup restores");
        assert_eq!(
            std::fs::read(root.join("server.properties")).expect("the restored file"),
            b"level-name=world"
        );

        let downloaded = agent_core::BackupProvider::download_backup(
            &provider,
            &id,
            agent_core::DownloadBackupRequest {
                backup_id: "backup-ext".to_owned(),
                store: store.clone(),
            },
        )
        .await
        .expect("the extension backup downloads");
        assert_ne!(downloaded, Vec::<u8>::new());

        agent_core::BackupProvider::delete_backup(
            &provider,
            &id,
            agent_core::DeleteBackupRequest {
                backup_id: "backup-ext".to_owned(),
                store,
            },
        )
        .await
        .expect("the extension backup is deleted");
        assert!(
            !adapter
                .archives
                .lock()
                .expect("not poisoned")
                .contains_key("game-ext/one.tar.gz")
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    type EnsuredNetwork = (String, String, String, String, String);

    #[derive(Default)]
    struct FakeNetworks {
        ensured: Mutex<Vec<EnsuredNetwork>>,
        removed: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl crate::network::ContainerNetworkProvisioner for FakeNetworks {
        async fn ensure_network(
            &self,
            name: &str,
            subnet: &str,
            gateway: &str,
            subnet_v6: &str,
            gateway_v6: &str,
        ) -> Result<(), DomainError> {
            self.ensured.lock().expect("not poisoned").push((
                name.to_owned(),
                subnet.to_owned(),
                gateway.to_owned(),
                subnet_v6.to_owned(),
                gateway_v6.to_owned(),
            ));
            Ok(())
        }

        async fn remove_network(&self, name: &str) -> Result<(), DomainError> {
            self.removed
                .lock()
                .expect("not poisoned")
                .push(name.to_owned());
            Ok(())
        }
    }

    #[test]
    fn force_outgoing_ip_is_enabled_when_the_server_has_an_allocation() {
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::from([
                ("ip".to_owned(), "10.0.0.20".to_owned()),
                ("port".to_owned(), "25565".to_owned()),
            ]),
        )
        .expect("a valid spec");
        let settings = settings_for("game-1", &spec);
        assert_eq!(settings["allocations"]["force_outgoing_ip"], true);
    }

    #[test]
    fn allocations_carry_the_firewall_owned_ports_flag() {
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::from([
                ("ip".to_owned(), "10.0.0.20".to_owned()),
                ("port".to_owned(), "25565".to_owned()),
            ]),
        )
        .expect("a valid spec");
        let settings = settings_for("game-1", &spec);
        assert_eq!(settings["allocations"]["firewall_owned_ports"], true);
    }

    #[test]
    fn configuration_records_carry_the_firewall_owned_ports_flag() {
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::from([
                ("ip".to_owned(), "10.0.0.20".to_owned()),
                ("port".to_owned(), "25565".to_owned()),
            ]),
        )
        .expect("a valid spec");
        let config = InstanceConfiguration {
            cores: 1,
            memory_mb: 512,
            disk_gb: 5,
            image: "pelican:vanilla".to_owned(),
            environment: BTreeMap::new(),
            startup: "echo hello".to_owned(),
            allocations: vec![agent_core::lifecycle::InstanceAllocation {
                id: "alloc-1".to_owned(),
                ip: "10.0.0.20".to_owned(),
                port: 25565,
                primary: true,
            }],
            mounts: Vec::new(),
            process_configuration: "{}".to_owned(),
            extras: BTreeMap::new(),
        };
        let record = record_for_config("game-1", &spec, &config, false);
        assert_eq!(
            record.settings()["allocations"]["firewall_owned_ports"],
            true
        );
    }

    #[tokio::test]
    async fn create_ensures_the_dedicated_docker_network() {
        let networks = Arc::new(FakeNetworks::default());
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let transport: Arc<dyn WingsTransport> = Arc::new(FakeFork::default());
        let directory = temp_directory("networks");
        let provider = WingsProvider::new(WingsClient::new(transport), shim)
            .with_data_directory(directory.clone())
            .with_network_provisioner(networks.clone());
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::from([
                ("uuid".to_owned(), "game-1".to_owned()),
                ("ip".to_owned(), "10.0.0.20".to_owned()),
                ("port".to_owned(), "25565".to_owned()),
            ]),
        )
        .expect("a valid spec");

        let id = provider
            .create(spec, Box::new(RecordingSink::default()))
            .await
            .expect("created");
        let expected =
            PrivateNetwork::for_instance(InstanceKind::Game, "game-1").expect("a network");
        let ensured = networks.ensured.lock().expect("not poisoned").clone();
        assert_eq!(
            ensured,
            vec![(
                "ip-10-0-0-20".to_owned(),
                expected.cidr(),
                expected.gateway().to_string(),
                expected.v6_cidr(),
                expected.v6_gateway().to_string(),
            )]
        );

        provider.delete(&id).await.expect("deleted");
        assert_eq!(
            networks.removed.lock().expect("not poisoned").clone(),
            vec!["ip-10-0-0-20".to_owned()]
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
    #[tokio::test]
    async fn snapshot_reports_instances_locations_and_service_health() {
        let directory = temp_directory("status");
        let fake = FakeFork::default();
        {
            let mut state = fake.lock();
            state
                .servers
                .insert("game-starting".to_owned(), "starting".to_owned());
            state
                .servers
                .insert("game-stopping".to_owned(), "stopping".to_owned());
            state
                .servers
                .insert("game-running".to_owned(), "running".to_owned());
        }
        let provider = provider_with_directory(fake, directory.clone());
        std::fs::create_dir_all(directory.join("game-running")).expect("the server directory");
        std::fs::write(directory.join("game-running/level.dat"), vec![0_u8; 100])
            .expect("the server file");

        let status = agent_core::status::StatusProvider::snapshot(&provider)
            .await
            .expect("a snapshot");

        assert_eq!(status.service.service, "wings");
        assert!(status.service.healthy);
        let by_provider: BTreeMap<&str, InstanceState> = status
            .instances
            .iter()
            .map(|instance| (instance.provider_id.as_str(), instance.state))
            .collect();
        assert_eq!(by_provider["game-starting"], InstanceState::Starting);
        assert_eq!(by_provider["game-stopping"], InstanceState::Stopping);
        assert_eq!(by_provider["game-running"], InstanceState::Running);
        let running = status
            .instances
            .iter()
            .find(|instance| instance.provider_id == "game-running")
            .expect("the running server");
        assert_eq!(running.kind, InstanceKind::Game);
        assert_eq!(running.uptime_seconds, 120);
        assert_eq!(running.rx_bytes, 100);
        assert_eq!(running.tx_bytes, 200);

        let location = status
            .locations
            .iter()
            .find(|location| location.path.as_deref() == Some(directory.to_string_lossy().as_ref()))
            .expect("the game data location");
        assert_eq!(location.used_bytes, Some(100));
        assert!(
            location.total_bytes.is_some_and(|total| total > 0),
            "capacity is reported when the host can measure it"
        );
        assert_eq!(
            location.path.as_deref(),
            Some(directory.to_string_lossy().as_ref())
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    struct UnreachableFork;

    #[async_trait]
    impl WingsTransport for UnreachableFork {
        async fn request(
            &self,
            _method: &str,
            _path: &str,
            _body: Option<&str>,
        ) -> Result<String, WingsError> {
            Err(WingsError::Transport("connection refused".to_owned()))
        }
    }

    #[tokio::test]
    async fn an_unreachable_wings_reports_unhealthy_with_the_reason() {
        let transport: Arc<dyn WingsTransport> = Arc::new(UnreachableFork);
        let provider = WingsProvider::new(
            WingsClient::new(transport),
            Shim::new(wings_shim::Credentials::new("id", "token")),
        );
        let status = agent_core::status::StatusProvider::snapshot(&provider)
            .await
            .expect("a snapshot with an unhealthy service");

        assert!(!status.service.healthy);
        assert!(
            status
                .service
                .error
                .as_deref()
                .is_some_and(|error| error.contains("connection refused")),
            "{:?}",
            status.service.error
        );
        assert_eq!(status.instances, Vec::new());
    }

    #[test]
    fn the_wings_provider_declares_status_support() {
        let transport: Arc<dyn WingsTransport> = Arc::new(FakeFork::default());
        let provider = WingsProvider::new(
            WingsClient::new(transport),
            Shim::new(wings_shim::Credentials::new("id", "token")),
        );
        assert!(agent_core::status::StatusProvider::supports_status(
            &provider
        ));
    }

    struct FakePortInspector {
        bindings: Arc<AtomicBool>,
    }

    #[async_trait]
    impl crate::network::ContainerPortInspector for FakePortInspector {
        async fn host_port_bindings(&self, _uuid: &str) -> Result<bool, DomainError> {
            Ok(self.bindings.load(Ordering::SeqCst))
        }
    }

    #[tokio::test]
    async fn a_game_container_with_host_port_bindings_needs_a_recreate() {
        let bindings = Arc::new(AtomicBool::new(true));
        let transport: Arc<dyn WingsTransport> = Arc::new(FakeFork::default());
        let provider = WingsProvider::new(
            WingsClient::new(transport),
            Shim::new(wings_shim::Credentials::new("id", "token")),
        )
        .with_port_inspector(Arc::new(FakePortInspector {
            bindings: Arc::clone(&bindings),
        }));
        let id = ExternalId::new("game-1");

        assert!(
            provider
                .needs_firewall_recreate(&id)
                .await
                .expect("the inspection")
        );
        bindings.store(false, Ordering::SeqCst);
        assert!(
            !provider
                .needs_firewall_recreate(&id)
                .await
                .expect("the inspection")
        );
    }

    #[tokio::test]
    async fn recreating_a_game_container_drops_the_host_port_bindings() {
        let bindings = Arc::new(AtomicBool::new(true));
        let shim = Shim::new(wings_shim::Credentials::new("id", "token"));
        let fake = FakeFork::default().with_port_bindings(Arc::clone(&bindings));
        let state = Arc::clone(&fake.state);
        let transport: Arc<dyn WingsTransport> = Arc::new(fake);
        let directory = temp_directory("recreate");
        let provider = WingsProvider::new(WingsClient::new(transport), shim.clone())
            .with_data_directory(directory.clone())
            .with_network_provisioner(Arc::new(FakeNetworks::default()))
            .with_port_inspector(Arc::new(FakePortInspector {
                bindings: Arc::clone(&bindings),
            }));
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::from([
                ("uuid".to_owned(), "game-1".to_owned()),
                ("ip".to_owned(), "10.0.0.20".to_owned()),
                ("port".to_owned(), "25565".to_owned()),
            ]),
        )
        .expect("a valid spec");
        let id = provider
            .create(spec, Box::new(RecordingSink::default()))
            .await
            .expect("the server is created");

        assert!(
            provider
                .needs_firewall_recreate(&id)
                .await
                .expect("inspect")
        );
        provider
            .recreate_for_firewall(&id)
            .await
            .expect("the container is recreated");

        assert!(!bindings.load(Ordering::SeqCst));
        assert!(
            !provider
                .needs_firewall_recreate(&id)
                .await
                .expect("inspect")
        );
        let record = shim.state_of(id.as_str()).expect("the shim record");
        assert_eq!(record, InstanceState::Stopped);
        let published = provider
            .servers()
            .get(id.as_str())
            .expect("state")
            .record
            .clone();
        assert_eq!(
            published.settings()["allocations"]["firewall_owned_ports"],
            true
        );
        assert!(state.lock().expect("not poisoned").syncs >= 1);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
