//! Wings configuration credentials, game-container port ownership, and the
//! supervisor that runs Wings against its rendered configuration.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tokio::process::Command;
use tokio::sync::watch;

/// The credential and shim address the agent renders into Wings' configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WingsCredentials {
    /// The token id Wings authenticates with.
    pub token_id: String,
    /// The token Wings authenticates with.
    pub token: String,
    /// The shim URL Wings treats as the panel remote.
    pub shim_url: String,
}

/// Whether an existing game container still publishes Docker host ports and
/// how to recreate it so the node firewall owns them.
#[async_trait]
pub trait GamePortOwnership: Send + Sync {
    /// Whether the container still has Docker host port bindings.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure when Docker cannot be inspected.
    async fn needs_recreate(&self, provider_id: &str) -> Result<bool, DomainError>;

    /// Recreate the container through Wings so its host port bindings are
    /// dropped and it moves to its private bridge.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure when Wings cannot recreate it.
    async fn recreate(&self, provider_id: &str) -> Result<(), DomainError>;
}

/// A process launcher the supervisor drives, fakeable in tests.
#[async_trait]
pub trait ChildProcess: Send + Sync {
    /// Start a child against `config_path`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the process cannot start.
    async fn spawn(&self, config_path: &Path) -> Result<Box<dyn RunningChild>, DomainError>;
}

/// A running child process the supervisor can stop.
#[async_trait]
pub trait RunningChild: Send {
    /// Stop the child and wait for it to exit.
    ///
    /// # Errors
    ///
    /// Returns the process failure when it cannot be stopped.
    async fn stop(&mut self) -> Result<(), DomainError>;
}

/// The production launcher: runs the Wings binary with `--config`.
#[derive(Debug, Clone)]
pub struct CommandChildProcess {
    program: String,
}

impl CommandChildProcess {
    /// Launch `program` as Wings.
    #[must_use]
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
        }
    }
}

struct CommandChild {
    child: tokio::process::Child,
}

#[async_trait]
impl ChildProcess for CommandChildProcess {
    async fn spawn(&self, config_path: &Path) -> Result<Box<dyn RunningChild>, DomainError> {
        let mut command = Command::new(&self.program);
        command.arg("--config").arg(config_path);
        command.kill_on_drop(true);
        let child = command
            .spawn()
            .map_err(|error| DomainError::unavailable(format!("starting wings: {error}")))?;
        Ok(Box::new(CommandChild { child }))
    }
}

#[async_trait]
impl RunningChild for CommandChild {
    async fn stop(&mut self) -> Result<(), DomainError> {
        let _ = self.child.kill().await;
        Ok(())
    }
}

/// Starts Wings against its rendered configuration, restarts it when the
/// configuration changes, and stops it on shutdown.
pub struct WingsSupervisor {
    process: std::sync::Arc<dyn ChildProcess>,
    config_path: PathBuf,
    updates: watch::Receiver<String>,
    running: Option<Box<dyn RunningChild>>,
    last_config: Option<String>,
}

impl WingsSupervisor {
    /// Build a supervisor watching `updates` for rendered configuration text.
    #[must_use]
    pub fn new(
        process: std::sync::Arc<dyn ChildProcess>,
        config_path: impl Into<PathBuf>,
        updates: watch::Receiver<String>,
    ) -> Self {
        Self {
            process,
            config_path: config_path.into(),
            updates,
            running: None,
            last_config: None,
        }
    }

    /// Run until `shutdown` resolves, restarting Wings on each new
    /// configuration.
    ///
    /// # Errors
    ///
    /// Returns the child process failure when Wings cannot start or stop.
    pub async fn run<F>(mut self, shutdown: F) -> Result<(), DomainError>
    where
        F: Future<Output = ()> + Send,
    {
        tokio::pin!(shutdown);
        let mut updates = self.updates.clone();
        let initial = updates.borrow_and_update().clone();
        if !initial.trim().is_empty() {
            self.start(&initial).await?;
        } else if let Ok(rendered) = std::fs::read_to_string(&self.config_path) {
            self.start(&rendered).await?;
        }

        loop {
            tokio::select! {
                () = &mut shutdown => {
                    self.stop().await?;
                    return Ok(());
                }
                changed = updates.changed() => {
                    if changed.is_err() {
                        self.stop().await?;
                        return Ok(());
                    }
                    let next = updates.borrow_and_update().clone();
                    if next.trim().is_empty() || self.last_config.as_deref() == Some(next.as_str()) {
                        continue;
                    }
                    self.restart(&next).await?;
                }
            }
        }
    }

    async fn start(&mut self, rendered: &str) -> Result<(), DomainError> {
        if self.running.is_some() {
            self.stop().await?;
        }
        let child = self.process.spawn(&self.config_path).await?;
        self.running = Some(child);
        self.last_config = Some(rendered.to_owned());
        Ok(())
    }

    async fn restart(&mut self, rendered: &str) -> Result<(), DomainError> {
        self.stop().await?;
        self.start(rendered).await
    }

    async fn stop(&mut self) -> Result<(), DomainError> {
        if let Some(mut child) = self.running.take() {
            child.stop().await?;
        }
        Ok(())
    }
}
