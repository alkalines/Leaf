//! Authenticated Unix-socket IPC for the Incus executor.
//!
//! There is no TCP listener in this crate. Each connection authenticates with
//! the node-local executor token before any request is read; every frame is a
//! 4-byte big-endian length followed by JSON, bounded to [`MAX_FRAME_BYTES`].

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::protocol::{
    DeletePoolRequest, ExecutorRequest, ExecutorResponse, InstanceCreateRequest,
    InstanceNameRequest, InstanceStatus, InstanceSummary, PoolRequest, PoolSummary,
};
use crate::service::{ExecutorError, IncusExecutor};

/// Maximum size of one JSON frame, in bytes.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Environment variable that carries the node-local executor token.
pub const TOKEN_ENV: &str = "LEAF_INCUS_EXECUTOR_TOKEN";

/// The node-local secret that authenticates IPC callers.
#[derive(Clone)]
pub struct ExecutorToken(Arc<str>);

impl ExecutorToken {
    /// Build a token from the caller-supplied secret.
    #[must_use]
    pub fn new(token: impl Into<Arc<str>>) -> Self {
        Self(token.into())
    }

    /// Read the token from [`TOKEN_ENV`].
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Rejected`] when the variable is missing or
    /// empty.
    pub fn from_env() -> Result<Self, ExecutorError> {
        let token = std::env::var(TOKEN_ENV).map_err(|_| ExecutorError::Rejected {
            message: format!("{TOKEN_ENV} is not set"),
        })?;
        if token.is_empty() {
            return Err(ExecutorError::Rejected {
                message: format!("{TOKEN_ENV} is empty"),
            });
        }
        Ok(Self::new(token))
    }

    fn expose(&self) -> &str {
        &self.0
    }

    fn matches(&self, candidate: &str) -> bool {
        constant_time_eq(self.0.as_bytes(), candidate.as_bytes())
    }
}

impl fmt::Debug for ExecutorToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ExecutorToken([redacted])")
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let length = left.len().max(right.len());
    for index in 0..length {
        let left_byte = left.get(index).copied().unwrap_or(0);
        let right_byte = right.get(index).copied().unwrap_or(0);
        difference |= usize::from(left_byte ^ right_byte);
    }
    difference == 0
}

#[derive(Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthFrame {
    token: String,
}

#[derive(Serialize, serde::Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
enum AuthResponse {
    Ok,
    Denied { error: ExecutorError },
}

enum FrameReadError {
    Closed,
    TooLarge { size: usize },
    Invalid(ExecutorError),
    Io(ExecutorError),
}

fn io_error(error: &std::io::Error) -> ExecutorError {
    ExecutorError::Io {
        message: error.to_string(),
    }
}

async fn read_frame_bytes(stream: &mut UnixStream) -> Result<Vec<u8>, FrameReadError> {
    let mut header = [0u8; 4];
    match stream.read_exact(&mut header).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(FrameReadError::Closed);
        }
        Err(error) => return Err(FrameReadError::Io(io_error(&error))),
    }
    let size = usize::try_from(u32::from_be_bytes(header)).unwrap_or(usize::MAX);
    if size > MAX_FRAME_BYTES {
        return Err(FrameReadError::TooLarge { size });
    }
    if size == 0 {
        return Err(FrameReadError::Invalid(ExecutorError::Protocol {
            message: "empty frame".to_owned(),
        }));
    }
    let mut body = vec![0u8; size];
    stream
        .read_exact(&mut body)
        .await
        .map_err(|error| FrameReadError::Io(io_error(&error)))?;
    Ok(body)
}

async fn write_frame<T: Serialize>(
    stream: &mut UnixStream,
    value: &T,
) -> Result<(), ExecutorError> {
    let body = serde_json::to_vec(value).map_err(|error| ExecutorError::Protocol {
        message: format!("cannot encode frame: {error}"),
    })?;
    let size = u32::try_from(body.len()).map_err(|_| ExecutorError::FrameTooLarge {
        size: body.len(),
        limit: MAX_FRAME_BYTES,
    })?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(ExecutorError::FrameTooLarge {
            size: body.len(),
            limit: MAX_FRAME_BYTES,
        });
    }
    stream
        .write_all(&size.to_be_bytes())
        .await
        .map_err(|error| io_error(&error))?;
    stream
        .write_all(&body)
        .await
        .map_err(|error| io_error(&error))?;
    stream.flush().await.map_err(|error| io_error(&error))?;
    Ok(())
}

async fn read_message<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T, ExecutorError> {
    match read_frame_bytes(stream).await {
        Ok(body) => serde_json::from_slice(&body).map_err(|error| ExecutorError::Protocol {
            message: format!("invalid message: {error}"),
        }),
        Err(FrameReadError::Closed) => Err(ExecutorError::Protocol {
            message: "connection closed".to_owned(),
        }),
        Err(FrameReadError::TooLarge { size }) => Err(ExecutorError::FrameTooLarge {
            size,
            limit: MAX_FRAME_BYTES,
        }),
        Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => Err(error),
    }
}

fn deserialize_request(body: &[u8]) -> Result<ExecutorRequest, ExecutorError> {
    serde_json::from_slice::<ExecutorRequest>(body).map_err(|error| {
        let message = error.to_string();
        match unknown_field_name(&message) {
            Some(field) => ExecutorError::Validation {
                field,
                reason: "field is not part of the executor protocol".to_owned(),
            },
            None => ExecutorError::Validation {
                field: "request".to_owned(),
                reason: format!("invalid request: {message}"),
            },
        }
    })
}

fn unknown_field_name(message: &str) -> Option<String> {
    let marker = "unknown field `";
    let start = message.find(marker)? + marker.len();
    let rest = &message[start..];
    let end = rest.find('`')?;
    Some(rest[..end].to_owned())
}

/// Serve executor requests over a Unix socket until the listener fails.
///
/// Each connection authenticates with `token` before any request is read.
/// Concurrent connections are handled independently.
pub async fn serve(
    listener: UnixListener,
    executor: Arc<IncusExecutor>,
    token: Arc<ExecutorToken>,
) {
    loop {
        let Ok((stream, _peer)) = listener.accept().await else {
            break;
        };
        let executor = Arc::clone(&executor);
        let token = Arc::clone(&token);
        tokio::spawn(async move {
            handle_connection(stream, executor, &token).await;
        });
    }
}

async fn handle_connection(
    mut stream: UnixStream,
    executor: Arc<IncusExecutor>,
    token: &ExecutorToken,
) {
    let auth = match read_frame_bytes(&mut stream).await {
        Ok(body) => serde_json::from_slice::<AuthFrame>(&body),
        Err(FrameReadError::Closed) => return,
        Err(FrameReadError::TooLarge { size }) => {
            let error = ExecutorError::FrameTooLarge {
                size,
                limit: MAX_FRAME_BYTES,
            };
            let _ = write_frame(&mut stream, &AuthResponse::Denied { error }).await;
            return;
        }
        Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => {
            let _ = write_frame(&mut stream, &AuthResponse::Denied { error }).await;
            return;
        }
    };
    let authorized = auth.is_ok_and(|frame| token.matches(&frame.token));
    if !authorized {
        let _ = write_frame(
            &mut stream,
            &AuthResponse::Denied {
                error: ExecutorError::Unauthorized,
            },
        )
        .await;
        return;
    }
    if write_frame(&mut stream, &AuthResponse::Ok).await.is_err() {
        return;
    }

    loop {
        let body = match read_frame_bytes(&mut stream).await {
            Ok(body) => body,
            Err(FrameReadError::Closed) => return,
            Err(FrameReadError::TooLarge { size }) => {
                let error = ExecutorError::FrameTooLarge {
                    size,
                    limit: MAX_FRAME_BYTES,
                };
                let _ = write_frame(&mut stream, &ExecutorResponse::Error { error }).await;
                return;
            }
            Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => {
                if write_frame(&mut stream, &ExecutorResponse::Error { error })
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
        };
        let request = match deserialize_request(&body) {
            Ok(request) => request,
            Err(error) => {
                if write_frame(&mut stream, &ExecutorResponse::Error { error })
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
        };
        let response = executor.execute(request).await;
        if write_frame(&mut stream, &response).await.is_err() {
            return;
        }
    }
}

/// A typed client for the Incus executor's Unix socket.
pub struct IncusExecutorClient {
    stream: UnixStream,
}

impl IncusExecutorClient {
    /// Connect to the executor socket and authenticate with `token`.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Unauthorized`] for a wrong token and
    /// [`ExecutorError::Io`] when the socket cannot be reached.
    pub async fn connect(
        path: impl AsRef<Path>,
        token: Arc<ExecutorToken>,
    ) -> Result<Self, ExecutorError> {
        let mut stream = UnixStream::connect(path)
            .await
            .map_err(|error| io_error(&error))?;
        let auth = AuthFrame {
            token: token.expose().to_owned(),
        };
        write_frame(&mut stream, &auth).await?;
        match read_message::<AuthResponse>(&mut stream).await? {
            AuthResponse::Ok => Ok(Self { stream }),
            AuthResponse::Denied { error } => Err(error),
        }
    }

    /// Send one typed request and return the executor response.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured error, or [`ExecutorError::Protocol`]
    /// when the stream carries an unexpected response.
    pub async fn send(
        &mut self,
        request: ExecutorRequest,
    ) -> Result<ExecutorResponse, ExecutorError> {
        write_frame(&mut self.stream, &request).await?;
        let response: ExecutorResponse = read_message(&mut self.stream).await?;
        match response {
            ExecutorResponse::Error { error } => Err(error),
            other => Ok(other),
        }
    }

    /// Create a storage pool backed by a confined data-root path.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn create_pool(
        &mut self,
        request: PoolRequest,
    ) -> Result<PoolSummary, ExecutorError> {
        match self.send(ExecutorRequest::CreatePool(request)).await? {
            ExecutorResponse::Pool { pool } => Ok(pool),
            other => Err(unexpected(&other)),
        }
    }

    /// Remove a storage pool by name.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn delete_pool(&mut self, name: impl Into<String>) -> Result<(), ExecutorError> {
        let request = ExecutorRequest::DeletePool(DeletePoolRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// List the daemon's storage pools.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn list_pools(&mut self) -> Result<Vec<PoolSummary>, ExecutorError> {
        match self.send(ExecutorRequest::ListPools).await? {
            ExecutorResponse::Pools { pools } => Ok(pools),
            other => Err(unexpected(&other)),
        }
    }

    /// List the daemon's instances.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn list_instances(&mut self) -> Result<Vec<InstanceSummary>, ExecutorError> {
        match self.send(ExecutorRequest::ListInstances).await? {
            ExecutorResponse::Instances { instances } => Ok(instances),
            other => Err(unexpected(&other)),
        }
    }

    /// Read one instance's status.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn instance_status(
        &mut self,
        name: impl Into<String>,
    ) -> Result<InstanceStatus, ExecutorError> {
        let request = ExecutorRequest::InstanceStatus(InstanceNameRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Instance { instance } => Ok(instance),
            other => Err(unexpected(&other)),
        }
    }

    /// Create one instance.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn create_instance(
        &mut self,
        request: InstanceCreateRequest,
    ) -> Result<(), ExecutorError> {
        match self.send(ExecutorRequest::CreateInstance(request)).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Start one instance.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn start_instance(&mut self, name: impl Into<String>) -> Result<(), ExecutorError> {
        let request = ExecutorRequest::StartInstance(InstanceNameRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Stop one instance gracefully.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn stop_instance(&mut self, name: impl Into<String>) -> Result<(), ExecutorError> {
        let request = ExecutorRequest::StopInstance(InstanceNameRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Stop one instance without waiting for the guest to cooperate.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn force_stop_instance(
        &mut self,
        name: impl Into<String>,
    ) -> Result<(), ExecutorError> {
        let request = ExecutorRequest::ForceStopInstance(InstanceNameRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Remove one instance.
    ///
    /// # Errors
    ///
    /// Returns the executor's structured refusal.
    pub async fn delete_instance(&mut self, name: impl Into<String>) -> Result<(), ExecutorError> {
        let request = ExecutorRequest::DeleteInstance(InstanceNameRequest { name: name.into() });
        match self.send(request).await? {
            ExecutorResponse::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }
}

fn unexpected(response: &ExecutorResponse) -> ExecutorError {
    ExecutorError::Protocol {
        message: format!("unexpected response: {response:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_comparison_matches_only_equal_tokens() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"secre"));
        assert!(!constant_time_eq(b"", b"x"));
    }

    #[test]
    fn unknown_fields_are_extracted_from_deserialization_errors() {
        assert_eq!(
            unknown_field_name("unknown field `script`, expected `uplink`"),
            Some("script".to_owned())
        );
        assert_eq!(unknown_field_name("missing field `token`"), None);
    }
}
