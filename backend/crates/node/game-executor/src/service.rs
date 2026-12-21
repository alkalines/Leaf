//! The game executor service: owns the Wings process lifecycle and the
//! node-local shim credential.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::config::{GameExecutorConfig, NodeLocalCredential};
use crate::error::GameExecutorError;
use crate::runner::{ProcessCommand, ProcessHandle, ProcessRunner};

/// Environment variable carrying the node-local shim credential.
pub const CREDENTIAL_ENV: &str = "LEAF_WINGS_SHIM_CREDENTIAL";
/// Environment variable carrying the credential file path.
pub const CREDENTIAL_FILE_ENV: &str = "LEAF_WINGS_SHIM_CREDENTIAL_FILE";
/// Environment variable carrying the shim endpoint.
pub const SHIM_ENDPOINT_ENV: &str = "LEAF_WINGS_SHIM_ENDPOINT";
/// Environment variable pointing the Docker client at the policy broker.
pub const DOCKER_HOST_ENV: &str = "DOCKER_HOST";
/// Environment variable naming the private game network.
pub const GAME_NETWORK_ENV: &str = "LEAF_GAME_NETWORK";

/// The restricted `PATH` handed to Wings.
const WINGS_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The network namespace the game executor runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// A private game network, never the host network.
    PrivateGameNetwork,
}

/// A Linux capability the game executor holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {}

/// How the game executor reaches Docker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerAccess {
    /// Only through the Docker policy broker's Unix socket, never the Docker
    /// socket itself.
    PolicyBrokerSocketOnly,
}

/// What the deployment must grant the game executor.
///
/// The executor runs on a private game network with no host network, no added
/// capabilities, and Docker access only through the policy broker socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutorRequirements {
    /// The network the executor and Wings run on.
    pub network: NetworkMode,
    /// The complete capability set granted to the executor.
    pub capabilities: &'static [Capability],
    /// How the executor reaches Docker.
    pub docker: DockerAccess,
}

/// The requirements the game executor declares to its deployment.
pub const REQUIREMENTS: ExecutorRequirements = ExecutorRequirements {
    network: NetworkMode::PrivateGameNetwork,
    capabilities: &[],
    docker: DockerAccess::PolicyBrokerSocketOnly,
};

/// The game executor's observed status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GameExecutorStatus {
    /// Wings is running.
    Running,
    /// Wings is not running and has not failed.
    Stopped,
    /// Wings failed to start or exited unexpectedly.
    Failed {
        /// Why Wings failed.
        reason: String,
    },
}

/// A freshly rotated node-local credential.
#[derive(Clone)]
pub struct NewCredential {
    secret: String,
    credential_file: PathBuf,
}

impl NewCredential {
    /// The new credential value.
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// The credential file the value was written to.
    #[must_use]
    pub fn credential_file(&self) -> &Path {
        &self.credential_file
    }
}

impl fmt::Debug for NewCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewCredential")
            .field("secret", &"[redacted]")
            .field("credential_file", &self.credential_file)
            .finish()
    }
}

struct ExecutorState {
    handle: Option<ProcessHandle>,
    failure: Option<String>,
    credential: NodeLocalCredential,
}

/// The game executor: spawns, stops, and restarts Wings behind a process port.
pub struct GameExecutor {
    config: GameExecutorConfig,
    runner: Arc<dyn ProcessRunner>,
    lifecycle: tokio::sync::Mutex<()>,
    state: Mutex<ExecutorState>,
}

impl GameExecutor {
    /// Build an executor over a validated config and its process runner.
    #[must_use]
    pub fn new(config: GameExecutorConfig, runner: Arc<dyn ProcessRunner>) -> Self {
        let credential = config.node_local_credential().clone();
        Self {
            config,
            runner,
            lifecycle: tokio::sync::Mutex::new(()),
            state: Mutex::new(ExecutorState {
                handle: None,
                failure: None,
                credential,
            }),
        }
    }

    /// The executor's configuration.
    #[must_use]
    pub fn config(&self) -> &GameExecutorConfig {
        &self.config
    }

    /// The executor's current status.
    #[must_use]
    pub fn status(&self) -> GameExecutorStatus {
        let state = self.lock_state();
        if let Some(handle) = &state.handle {
            if self.runner.is_running(handle) {
                return GameExecutorStatus::Running;
            }
            let reason = state
                .failure
                .clone()
                .unwrap_or_else(|| "wings process is not running".to_owned());
            return GameExecutorStatus::Failed { reason };
        }
        match &state.failure {
            Some(reason) => GameExecutorStatus::Failed {
                reason: reason.clone(),
            },
            None => GameExecutorStatus::Stopped,
        }
    }

    /// Start Wings when it is not already running.
    ///
    /// The node-local credential is written to the configured credential file
    /// with mode `0600` before the process starts, and delivered through the
    /// explicit environment. Spawn failures are recorded so [`Self::status`]
    /// reports [`GameExecutorStatus::Failed`].
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::SpawnFailed`] when Wings cannot start, or
    /// [`GameExecutorError::Io`] when the credential file cannot be written.
    pub async fn start(&self) -> Result<(), GameExecutorError> {
        let _guard = self.lifecycle.lock().await;
        let existing = self.lock_state().handle.clone();
        if let Some(handle) = existing
            && self.runner.is_running(&handle)
        {
            return Ok(());
        }
        let credential = self.lock_state().credential.clone();
        if let Err(error) =
            write_credential_file(self.config.credential_file(), credential.expose_secret())
        {
            self.record_failure(error.to_string());
            return Err(error);
        }
        let command = self.build_command(&credential);
        match self.runner.spawn(&command).await {
            Ok(handle) => {
                let mut state = self.lock_state();
                state.handle = Some(handle);
                state.failure = None;
                Ok(())
            }
            Err(error) => {
                let reason = failure_reason(&error);
                self.record_failure(reason.clone());
                Err(GameExecutorError::SpawnFailed { reason })
            }
        }
    }

    /// Stop Wings when it is running.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::StopFailed`] when the process cannot be
    /// stopped; the handle is kept so a retry can stop it.
    pub async fn stop(&self) -> Result<(), GameExecutorError> {
        let _guard = self.lifecycle.lock().await;
        let handle = self.lock_state().handle.take();
        let Some(handle) = handle else {
            self.lock_state().failure = None;
            return Ok(());
        };
        match self.runner.stop(&handle).await {
            Ok(()) => {
                let mut state = self.lock_state();
                state.handle = None;
                state.failure = None;
                Ok(())
            }
            Err(error) => {
                let reason = failure_reason(&error);
                let mut state = self.lock_state();
                state.handle = Some(handle);
                state.failure = Some(reason.clone());
                Err(GameExecutorError::StopFailed { reason })
            }
        }
    }

    /// Generate a fresh node-local credential, write it with mode `0600`, and
    /// restart Wings when it is running.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::Io`] when randomness or the credential file
    /// fails, and [`GameExecutorError::StopFailed`] or
    /// [`GameExecutorError::SpawnFailed`] when Wings cannot be restarted.
    pub async fn rotate_credential(&self) -> Result<NewCredential, GameExecutorError> {
        let _guard = self.lifecycle.lock().await;
        let secret = generate_secret()?;
        let credential = NodeLocalCredential::new(secret)?;
        write_credential_file(self.config.credential_file(), credential.expose_secret())?;
        self.lock_state().credential = credential.clone();

        let handle = self.lock_state().handle.clone();
        let was_running = handle
            .as_ref()
            .is_some_and(|handle| self.runner.is_running(handle));
        if let Some(handle) = handle {
            if was_running && let Err(error) = self.runner.stop(&handle).await {
                let reason = failure_reason(&error);
                self.record_failure(reason.clone());
                return Err(GameExecutorError::StopFailed { reason });
            }
            self.lock_state().handle = None;
        }
        if was_running {
            let command = self.build_command(&credential);
            match self.runner.spawn(&command).await {
                Ok(handle) => {
                    let mut state = self.lock_state();
                    state.handle = Some(handle);
                    state.failure = None;
                }
                Err(error) => {
                    let reason = failure_reason(&error);
                    self.record_failure(reason.clone());
                    return Err(GameExecutorError::SpawnFailed { reason });
                }
            }
        }
        Ok(NewCredential {
            secret: credential.expose_secret().to_owned(),
            credential_file: self.config.credential_file().to_path_buf(),
        })
    }

    fn build_command(&self, credential: &NodeLocalCredential) -> ProcessCommand {
        let config = &self.config;
        ProcessCommand::new(
            config.wings_binary(),
            vec![
                "--config".to_owned(),
                config.wings_config().to_string_lossy().into_owned(),
            ],
        )
        .with_env("PATH", WINGS_PATH)
        .with_env(CREDENTIAL_ENV, credential.expose_secret())
        .with_env(
            CREDENTIAL_FILE_ENV,
            config.credential_file().to_string_lossy().into_owned(),
        )
        .with_env(SHIM_ENDPOINT_ENV, config.shim_endpoint().to_string())
        .with_env(
            DOCKER_HOST_ENV,
            format!("unix://{}", config.broker_socket().display()),
        )
        .with_env(GAME_NETWORK_ENV, config.game_network().to_owned())
    }

    fn record_failure(&self, reason: String) {
        let mut state = self.lock_state();
        state.handle = None;
        state.failure = Some(reason);
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ExecutorState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn failure_reason(error: &GameExecutorError) -> String {
    match error {
        GameExecutorError::SpawnFailed { reason } | GameExecutorError::StopFailed { reason } => {
            reason.clone()
        }
        other => other.to_string(),
    }
}

fn generate_secret() -> Result<String, GameExecutorError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| GameExecutorError::Io {
        message: format!("cannot read operating system randomness: {error}"),
    })?;
    Ok(hex_encode(&bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(DIGITS[usize::from(byte >> 4)]));
        encoded.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    encoded
}

fn io_error(context: &str, error: &std::io::Error) -> GameExecutorError {
    GameExecutorError::Io {
        message: format!("{context}: {error}"),
    }
}

fn write_credential_file(path: &Path, secret: &str) -> Result<(), GameExecutorError> {
    let parent = path.parent().ok_or_else(|| GameExecutorError::Io {
        message: "credential file has no parent directory".to_owned(),
    })?;
    let Some(name) = path.file_name().and_then(std::ffi::OsStr::to_str) else {
        return Err(GameExecutorError::Io {
            message: "credential file name is not valid UTF-8".to_owned(),
        });
    };
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.tmp-{}-{sequence}", std::process::id()));
    let result = write_and_rename(&temporary, path, parent, secret);
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn write_and_rename(
    temporary: &Path,
    destination: &Path,
    parent: &Path,
    secret: &str,
) -> Result<(), GameExecutorError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options
        .open(temporary)
        .map_err(|error| io_error("cannot create credential file", &error))?;
    file.write_all(secret.as_bytes())
        .map_err(|error| io_error("cannot write credential file", &error))?;
    file.write_all(b"\n")
        .map_err(|error| io_error("cannot write credential file", &error))?;
    file.sync_all()
        .map_err(|error| io_error("cannot sync credential file", &error))?;
    drop(file);
    std::fs::set_permissions(temporary, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| io_error("cannot set credential file permissions", &error))?;
    std::fs::rename(temporary, destination)
        .map_err(|error| io_error("cannot install credential file", &error))?;
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}
