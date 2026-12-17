//! Running non-interactive commands inside an instance.
//!
//! One primitive serves the panel's tools: Docker/Podman commands, file
//! manager operations, installers, and terminal commands.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::ExternalId;

/// The outcome of one command run inside an instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    /// The command's exit code.
    pub exit_code: i32,
    /// What the command wrote to standard output.
    pub stdout: String,
    /// What the command wrote to standard error.
    pub stderr: String,
}

/// Runs commands inside an instance.
#[async_trait]
pub trait ExecProvider: Send + Sync {
    /// Whether the provider serves command execution.
    fn supports_exec(&self) -> bool {
        false
    }

    /// Run one non-interactive command inside the instance and capture its
    /// exit code and output.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// execution, [`DomainError::NotFound`] for an unknown instance, and
    /// [`DomainError::Conflict`] when the instance is not running.
    async fn exec(&self, _id: &ExternalId, _command: &[String]) -> Result<ExecOutput, DomainError> {
        Err(DomainError::unsupported("exec"))
    }
}
