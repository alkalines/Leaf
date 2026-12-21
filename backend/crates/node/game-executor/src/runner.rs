//! Process execution for Wings behind a fake-able port.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use tokio::process::{Child, Command};

use crate::error::GameExecutorError;

/// An opaque handle to a spawned process.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProcessHandle(u64);

impl ProcessHandle {
    /// Build a handle from a process identifier.
    #[must_use]
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    /// The process identifier.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0
    }
}

/// The command and restricted environment used to spawn a process.
#[derive(Clone, PartialEq, Eq)]
pub struct ProcessCommand {
    program: PathBuf,
    args: Vec<String>,
    env: Vec<(String, String)>,
    working_dir: Option<PathBuf>,
}

impl ProcessCommand {
    /// Build a command with no inherited environment.
    #[must_use]
    pub fn new(program: impl Into<PathBuf>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            working_dir: None,
        }
    }

    /// Add one environment variable to the command's explicit environment.
    #[must_use]
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Set the command's working directory.
    #[must_use]
    pub fn with_working_dir(mut self, directory: impl Into<PathBuf>) -> Self {
        self.working_dir = Some(directory.into());
        self
    }

    /// The program to execute.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The program arguments.
    #[must_use]
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// The complete explicit environment.
    #[must_use]
    pub fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// Look up one explicit environment value.
    #[must_use]
    pub fn env_value(&self, key: &str) -> Option<&str> {
        self.env
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, value)| value.as_str())
    }

    /// The working directory, when set.
    #[must_use]
    pub fn working_dir(&self) -> Option<&Path> {
        self.working_dir.as_deref()
    }
}

impl fmt::Debug for ProcessCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let env: Vec<(&str, &str)> = self
            .env
            .iter()
            .map(|(key, value)| {
                if is_sensitive_key(key) {
                    (key.as_str(), "[redacted]")
                } else {
                    (key.as_str(), value.as_str())
                }
            })
            .collect();
        formatter
            .debug_struct("ProcessCommand")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("env", &env)
            .field("working_dir", &self.working_dir)
            .finish()
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    ["TOKEN", "CREDENTIAL", "SECRET", "PASSWORD"]
        .iter()
        .any(|word| upper.contains(word))
}

/// The port that owns process lifecycle for Wings.
#[async_trait]
pub trait ProcessRunner: Send + Sync {
    /// Spawn a process with the command's program, arguments, and environment.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::SpawnFailed`] when the process cannot be
    /// started.
    async fn spawn(&self, command: &ProcessCommand) -> Result<ProcessHandle, GameExecutorError>;

    /// Stop a previously spawned process.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::StopFailed`] when the process cannot be
    /// stopped.
    async fn stop(&self, handle: &ProcessHandle) -> Result<(), GameExecutorError>;

    /// Whether the process is still running.
    fn is_running(&self, handle: &ProcessHandle) -> bool;
}

/// The production runner that spawns real processes with `tokio::process`.
///
/// The child inherits stdout and stderr so Wings logs reach the container log
/// stream, and its environment is cleared before the command's explicit
/// variables are applied.
#[derive(Default)]
pub struct TokioProcessRunner {
    children: Mutex<HashMap<u64, Child>>,
}

impl TokioProcessRunner {
    /// Build a runner with no children.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_children(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Child>> {
        self.children.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ProcessRunner for TokioProcessRunner {
    async fn spawn(&self, command: &ProcessCommand) -> Result<ProcessHandle, GameExecutorError> {
        let mut builder = Command::new(command.program());
        builder.args(command.args()).env_clear();
        for (key, value) in command.env() {
            builder.env(key, value);
        }
        if let Some(directory) = command.working_dir() {
            builder.current_dir(directory);
        }
        builder
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        let child = builder
            .spawn()
            .map_err(|error| GameExecutorError::SpawnFailed {
                reason: format!("wings process could not start: {error}"),
            })?;
        let Some(pid) = child.id() else {
            return Err(GameExecutorError::SpawnFailed {
                reason: "wings process exited before a handle was assigned".to_owned(),
            });
        };
        let handle = ProcessHandle::new(u64::from(pid));
        self.lock_children().insert(handle.id(), child);
        Ok(handle)
    }

    async fn stop(&self, handle: &ProcessHandle) -> Result<(), GameExecutorError> {
        let child = self.lock_children().remove(&handle.id());
        let Some(mut child) = child else {
            return Ok(());
        };
        if let Err(error) = child.start_kill()
            && error.kind() != std::io::ErrorKind::InvalidInput
        {
            return Err(GameExecutorError::StopFailed {
                reason: format!("wings process could not be signalled: {error}"),
            });
        }
        child
            .wait()
            .await
            .map_err(|error| GameExecutorError::StopFailed {
                reason: format!("wings process did not exit: {error}"),
            })?;
        Ok(())
    }

    fn is_running(&self, handle: &ProcessHandle) -> bool {
        let mut children = self.lock_children();
        let Some(child) = children.get_mut(&handle.id()) else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            Ok(Some(_)) => {
                children.remove(&handle.id());
                false
            }
            Err(_) => false,
        }
    }
}
