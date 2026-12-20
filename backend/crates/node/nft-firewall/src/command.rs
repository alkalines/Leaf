//! The command runner the nftables adapter executes through.

use std::process::Stdio;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// The outcome of one command invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Process exit status.
    pub status: i32,
    /// Standard output.
    pub stdout: String,
    /// Standard error.
    pub stderr: String,
}

/// Runs one external command, with optional standard input.
#[async_trait]
pub trait CommandRunner: Send + Sync {
    /// Run `program` with `args` and optional `stdin`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the program cannot be spawned.
    async fn run(
        &self,
        program: &str,
        args: &[String],
        stdin: Option<String>,
    ) -> Result<CommandOutput, DomainError>;
}

/// The real runner over `tokio::process::Command`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemCommandRunner;

#[async_trait]
impl CommandRunner for SystemCommandRunner {
    async fn run(
        &self,
        program: &str,
        args: &[String],
        stdin: Option<String>,
    ) -> Result<CommandOutput, DomainError> {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command
            .spawn()
            .map_err(|error| DomainError::unavailable(format!("{program}: {error}")))?;

        if let Some(input) = stdin {
            let mut pipe = child.stdin.take().ok_or_else(|| {
                DomainError::unavailable(format!("{program}: stdin is unavailable"))
            })?;
            pipe.write_all(input.as_bytes())
                .await
                .map_err(|error| DomainError::unavailable(format!("{program}: {error}")))?;
            drop(pipe);
        }

        let output = child
            .wait_with_output()
            .await
            .map_err(|error| DomainError::unavailable(format!("{program}: {error}")))?;
        Ok(CommandOutput {
            status: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}
