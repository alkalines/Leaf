//! Shared fakes and builders for the game executor tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use game_executor::{
    GameExecutor, GameExecutorConfig, GameExecutorError, GameExecutorSettings, ProcessCommand,
    ProcessHandle, ProcessRunner,
};

#[derive(Default)]
struct FakeState {
    next_id: u64,
    spawns: Vec<ProcessCommand>,
    stops: Vec<ProcessHandle>,
    running: HashMap<u64, bool>,
    last_handle: Option<ProcessHandle>,
    spawn_error: Option<String>,
    stop_error: Option<String>,
}

/// A process runner that records spawns and stops without starting anything.
#[derive(Clone, Default)]
pub struct FakeRunner {
    state: Arc<Mutex<FakeState>>,
}

impl FakeRunner {
    /// Build an empty fake runner.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Make every spawn fail with `reason`.
    pub fn fail_spawn(&self, reason: &str) {
        self.state.lock().expect("lock").spawn_error = Some(reason.to_owned());
    }

    /// Make every stop fail with `reason`.
    pub fn fail_stop(&self, reason: &str) {
        self.state.lock().expect("lock").stop_error = Some(reason.to_owned());
    }

    /// The commands the runner was asked to spawn.
    #[must_use]
    pub fn spawns(&self) -> Vec<ProcessCommand> {
        self.state.lock().expect("lock").spawns.clone()
    }

    /// The handles the runner was asked to stop.
    #[must_use]
    pub fn stops(&self) -> Vec<ProcessHandle> {
        self.state.lock().expect("lock").stops.clone()
    }

    /// The handle returned by the most recent spawn.
    #[must_use]
    pub fn last_handle(&self) -> Option<ProcessHandle> {
        self.state.lock().expect("lock").last_handle.clone()
    }

    /// Simulate the process exiting on its own.
    pub fn mark_exited(&self) {
        let mut state = self.state.lock().expect("lock");
        if let Some(handle) = state.last_handle.clone() {
            state.running.insert(handle.id(), false);
        }
    }
}

#[async_trait]
impl ProcessRunner for FakeRunner {
    async fn spawn(&self, command: &ProcessCommand) -> Result<ProcessHandle, GameExecutorError> {
        let mut state = self.state.lock().expect("lock");
        if let Some(reason) = state.spawn_error.clone() {
            return Err(GameExecutorError::SpawnFailed { reason });
        }
        state.spawns.push(command.clone());
        state.next_id += 1;
        let handle = ProcessHandle::new(state.next_id);
        state.running.insert(handle.id(), true);
        state.last_handle = Some(handle.clone());
        Ok(handle)
    }

    async fn stop(&self, handle: &ProcessHandle) -> Result<(), GameExecutorError> {
        let mut state = self.state.lock().expect("lock");
        state.stops.push(handle.clone());
        if let Some(reason) = state.stop_error.clone() {
            return Err(GameExecutorError::StopFailed { reason });
        }
        state.running.insert(handle.id(), false);
        Ok(())
    }

    fn is_running(&self, handle: &ProcessHandle) -> bool {
        self.state
            .lock()
            .expect("lock")
            .running
            .get(&handle.id())
            .copied()
            .unwrap_or(false)
    }
}

/// A tempdir layout with workload roots, state, and fake Wings paths.
pub struct Layout {
    _temp: tempfile::TempDir,
    /// The allowed workload root.
    pub roots: PathBuf,
    /// The game server's data root under `roots`.
    pub data_root: PathBuf,
    /// A directory that stands in for the panel data directory.
    pub panel_data: PathBuf,
    /// The executor's own state directory.
    pub state: PathBuf,
    /// The credential file Wings reads.
    pub credential_file: PathBuf,
    /// The Docker policy broker's Unix socket.
    pub broker_socket: PathBuf,
    /// The Wings binary path.
    pub wings_binary: PathBuf,
    /// The Wings config path.
    pub wings_config: PathBuf,
}

impl Layout {
    /// Create the layout.
    #[must_use]
    pub fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let roots = temp.path().join("workloads");
        let data_root = roots.join("server-1");
        let panel_data = temp.path().join("panel-data");
        let state = temp.path().join("game-state");
        let credential_file = state.join("wings-credential");
        let broker_socket = state.join("docker-broker.sock");
        let wings_binary = temp.path().join("bin/wings");
        let wings_config = state.join("wings/config.yml");
        for directory in [&roots, &data_root, &panel_data, &state] {
            std::fs::create_dir_all(directory).expect("mkdir");
        }
        std::fs::create_dir_all(wings_config.parent().expect("parent")).expect("mkdir");
        Self {
            _temp: temp,
            roots: std::fs::canonicalize(&roots).expect("canonical roots"),
            data_root: std::fs::canonicalize(&data_root).expect("canonical data root"),
            panel_data: std::fs::canonicalize(&panel_data).expect("canonical panel data"),
            state: std::fs::canonicalize(&state).expect("canonical state"),
            credential_file,
            broker_socket,
            wings_binary,
            wings_config,
        }
    }

    /// Valid settings pointing at the layout.
    #[must_use]
    pub fn settings(&self) -> GameExecutorSettings {
        GameExecutorSettings {
            wings_binary: self.wings_binary.clone(),
            wings_config: self.wings_config.clone(),
            data_root: self.data_root.clone(),
            allowed_workload_roots: vec![self.roots.clone()],
            shim_endpoint: "unix:///tmp/leaf-shim.sock".to_owned(),
            node_local_credential: "node-local-credential-0123456789abcdef".to_owned(),
            panel_credentials: vec!["leafnode_read_panelcredential0123456789".to_owned()],
            panel_data_dir: Some(self.panel_data.clone()),
            game_network: "leaf-game".to_owned(),
            broker_socket: self.broker_socket.clone(),
            credential_file: self.credential_file.clone(),
        }
    }

    /// A validated config built from the layout settings.
    #[must_use]
    pub fn config(&self) -> GameExecutorConfig {
        GameExecutorConfig::new(self.settings()).expect("valid config")
    }

    /// An executor over the fake runner and the layout config.
    #[must_use]
    pub fn executor(&self, runner: &FakeRunner) -> GameExecutor {
        GameExecutor::new(self.config(), Arc::new(runner.clone()))
    }
}

/// Read a file's Unix permission bits.
#[must_use]
pub fn file_mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}
