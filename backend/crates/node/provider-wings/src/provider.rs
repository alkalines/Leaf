//! `WingsProvider`: `InstanceProvider` adapter over the Wings fork.
//!
//! Wings runs game servers. It fetches each server's configuration from the
//! panel; here the agent stands in for the panel, so `wings-shim` answers that
//! call with the data the agent received over gRPC, and this provider drives the
//! fork's own HTTP surface.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use agent_core::console::{ConsoleProvider, VncSession};
use agent_core::kind::InstanceKind;
use agent_core::lifecycle::{
    CloneRequest, LifecycleProvider, MigrateDiskRequest, MigrateRequest, RebuildRequest,
    ResizeRequest,
};
use agent_core::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider};
use agent_core::network::{
    BandwidthUsage, FirewallRuleSpec, NetworkProvider, VpcSubnetConfig, VpcTunnelConfig,
};
use agent_core::passthrough::{PassthroughDeviceInfo, PassthroughKind, PassthroughProvider};
use agent_core::provider::{
    ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::spec::InstanceSpec;
use agent_core::state::InstanceState;
use agent_core::stats::InstanceStats;
use agent_core::storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, StorageProvider,
    VolumeInfo,
};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};
use wings_shim::{InstallScript, ServerRecord, Shim};

use crate::files::{HttpFetcher, UrlFetcher};
use crate::{WingsClient, WingsError};

/// The default directory Wings keeps server files in.
const DEFAULT_DATA_DIRECTORY: &str = "/var/lib/pelican/volumes";

/// The provider that hosts game servers on the Wings fork.
#[derive(Clone)]
pub struct WingsProvider {
    client: WingsClient,
    shim: Shim,
    data_directory: PathBuf,
    fetcher: Arc<dyn UrlFetcher>,
    servers: Arc<Mutex<BTreeMap<String, ServerState>>>,
}

/// What the provider tracks for one server.
#[derive(Debug, Clone)]
struct ServerState {
    spec: InstanceSpec,
    record: ServerRecord,
}

impl WingsProvider {
    /// A provider talking to Wings through `client`, publishing each server's
    /// configuration to `shim` so the fork fetches it from there.
    #[must_use]
    pub fn new(client: WingsClient, shim: Shim) -> Self {
        Self {
            client,
            shim,
            data_directory: PathBuf::from(DEFAULT_DATA_DIRECTORY),
            fetcher: Arc::new(HttpFetcher),
            servers: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// Use `directory` as the parent of every server's base directory.
    #[must_use]
    pub fn with_data_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.data_directory = directory.into();
        self
    }

    /// Replace the HTTP client used to pull remote files into a server.
    #[must_use]
    pub fn with_url_fetcher(mut self, fetcher: Arc<dyn UrlFetcher>) -> Self {
        self.fetcher = fetcher;
        self
    }

    /// The base directory for one server's files.
    pub(crate) fn server_root(&self, id: &ExternalId) -> PathBuf {
        self.data_directory.join(id.as_str())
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
        let mut servers = self.servers();
        let Some(state) = servers.get_mut(uuid) else {
            return;
        };
        mutate(&mut state.record.settings);
        self.shim.put(state.record.clone());
    }
}

/// The uuid Wings uses for a server, which is the external id.
fn uuid_of(id: &ExternalId) -> &str {
    id.as_str()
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

/// The agent's state for a Wings environment state.
fn state_of(name: &str) -> InstanceState {
    match name {
        "running" => InstanceState::Running,
        "starting" | "installing" | "restoring_backup" => InstanceState::Provisioning,
        "stopping" | "offline" => InstanceState::Stopped,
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

    json!({
        "uuid": uuid,
        "id": 1,
        "meta": { "name": name },
        "suspended": false,
        "invocation": invocation,
        "skip_egg_scripts": false,
        "environment": {
            "SERVER_MEMORY": spec.memory_mb().to_string(),
            "SERVER_PORT": port.to_string(),
            "SERVER_IP": ip,
        },
        "labels": {},
        "allocations": {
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

/// Build the process configuration document Wings reads for a game server.
fn process_configuration_for(spec: &InstanceSpec) -> Value {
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
        settings: settings_for(uuid, spec),
        process_configuration: process_configuration(spec),
        install: install_for(spec),
        state: InstanceState::Stopped,
    }
}

/// Small helper so the record builder reads in one expression.
fn process_configuration(spec: &InstanceSpec) -> Value {
    process_configuration_for(spec)
}

#[async_trait]
impl InstanceProvider for WingsProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Game]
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

        self.servers()
            .insert(uuid.clone(), ServerState { spec, record });
        let id = ExternalId::new(uuid);
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.client
            .delete(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;
        self.shim.remove(uuid_of(id));
        self.servers().remove(uuid_of(id));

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
            disk_used_gb: server.utilization.disk_bytes / (1024 * 1024 * 1024),
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        self.client
            .console(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))
    }
}

impl agent_core::ExecProvider for WingsProvider {}
impl agent_core::BackupProvider for WingsProvider {}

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
        if let Some(hostname) = request.hostname {
            self.update_settings(uuid, |settings| {
                settings["meta"]["name"] = Value::String(hostname);
            });
        }
        progress.step("reinstalling the server", Some(30)).await;
        self.client
            .reinstall(uuid)
            .await
            .map_err(|error| domain_error(&error))?;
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

    use super::*;
    use crate::{WingsSink, WingsSocket, WingsStream, WingsTransport};

    /// What the fake fork remembers about the servers it holds.
    #[derive(Default)]
    struct ForkState {
        servers: BTreeMap<String, String>,
    }

    /// A transport that mimics the fork's HTTP and websocket surface.
    #[derive(Clone, Default)]
    struct FakeFork {
        state: Arc<Mutex<ForkState>>,
    }

    #[async_trait]
    impl WingsTransport for FakeFork {
        async fn request(
            &self,
            method: &str,
            path: &str,
            body: Option<&str>,
        ) -> Result<String, WingsError> {
            let mut state = self.state.lock().expect("not poisoned");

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
                    state.servers.insert(uuid, state_name.to_owned());
                    Ok("{}".to_owned())
                }
                ("DELETE", path) if path.starts_with("/api/servers/") => {
                    let uuid = path.trim_start_matches("/api/servers/");
                    if state.servers.remove(uuid).is_some() {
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
                    let Some(current) = state.servers.get_mut(uuid) else {
                        return Err(WingsError::Refused {
                            status: 404,
                            detail: "not found".to_owned(),
                        });
                    };
                    *current = match action {
                        "start" | "restart" => "running".to_owned(),
                        _ => "offline".to_owned(),
                    };
                    Ok("{}".to_owned())
                }
                ("POST", path) if path.ends_with("/reinstall") || path.ends_with("/sync") => {
                    Ok("{}".to_owned())
                }
                ("GET", path) if path.starts_with("/api/servers/") => {
                    let uuid = path.trim_start_matches("/api/servers/");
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
}
