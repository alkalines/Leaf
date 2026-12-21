//! Authenticated Unix-socket IPC for the host facts service.
//!
//! There is no TCP listener in this crate. Each connection authenticates with
//! the node-local host facts token before any request is read; every frame is
//! a 4-byte big-endian length followed by JSON, bounded to
//! [`MAX_FRAME_BYTES`].

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::error::HostFactsError;
use crate::facts::HostFacts;
use crate::service::HostFactsService;

/// Maximum size of one JSON frame, in bytes.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Environment variable that carries the node-local host facts token.
pub const TOKEN_ENV: &str = "LEAF_HOST_FACTS_TOKEN";

/// The node-local secret that authenticates IPC callers.
#[derive(Clone)]
pub struct HostFactsToken(Arc<str>);

impl HostFactsToken {
    /// Build a token from the caller-supplied secret.
    #[must_use]
    pub fn new(token: impl Into<Arc<str>>) -> Self {
        Self(token.into())
    }

    /// Read the token from [`TOKEN_ENV`].
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unauthorized`] when the variable is missing or
    /// empty.
    pub fn from_env() -> Result<Self, HostFactsError> {
        let token = std::env::var(TOKEN_ENV).map_err(|_| HostFactsError::Unauthorized)?;
        if token.is_empty() {
            return Err(HostFactsError::Unauthorized);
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

impl fmt::Debug for HostFactsToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HostFactsToken([redacted])")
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

/// The one operation a caller can ask the host facts service for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostFactsOp {
    /// Read the selected host facts.
    Facts,
}

/// One request to the host facts service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostFactsRequest {
    /// The requested operation.
    pub op: HostFactsOp,
}

impl HostFactsRequest {
    /// Build the facts request.
    #[must_use]
    pub const fn facts() -> Self {
        Self {
            op: HostFactsOp::Facts,
        }
    }
}

/// One response from the host facts service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostFactsResponse {
    /// The selected host facts.
    Facts {
        /// The validated host facts.
        facts: HostFacts,
    },
    /// The request failed.
    Error {
        /// The structured failure.
        error: HostFactsError,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthFrame {
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
enum AuthResponse {
    Ok,
    Denied { error: HostFactsError },
}

enum FrameReadError {
    Closed,
    TooLarge { size: usize },
    Invalid(HostFactsError),
    Io(HostFactsError),
}

fn io_error(error: &std::io::Error) -> HostFactsError {
    HostFactsError::Io {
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
        return Err(FrameReadError::Invalid(HostFactsError::Protocol {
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
) -> Result<(), HostFactsError> {
    let body = serde_json::to_vec(value).map_err(|error| HostFactsError::Protocol {
        message: format!("cannot encode frame: {error}"),
    })?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(HostFactsError::FrameTooLarge {
            size: body.len(),
            limit: MAX_FRAME_BYTES,
        });
    }
    let size = u32::try_from(body.len()).map_err(|_| HostFactsError::FrameTooLarge {
        size: body.len(),
        limit: MAX_FRAME_BYTES,
    })?;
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

async fn read_message<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T, HostFactsError> {
    match read_frame_bytes(stream).await {
        Ok(body) => serde_json::from_slice(&body).map_err(|error| HostFactsError::Protocol {
            message: format!("invalid message: {error}"),
        }),
        Err(FrameReadError::Closed) => Err(HostFactsError::Protocol {
            message: "connection closed".to_owned(),
        }),
        Err(FrameReadError::TooLarge { size }) => Err(HostFactsError::FrameTooLarge {
            size,
            limit: MAX_FRAME_BYTES,
        }),
        Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => Err(error),
    }
}

fn deserialize_request(body: &[u8]) -> Result<HostFactsRequest, HostFactsError> {
    serde_json::from_slice::<HostFactsRequest>(body).map_err(|error| HostFactsError::Protocol {
        message: format!("invalid request: {error}"),
    })
}

/// Serve host facts requests over a Unix socket until the listener fails.
///
/// Each connection authenticates with `token` before any request is read.
/// Concurrent connections are handled independently; each request reads the
/// host fresh, so a source failure is reported instead of a stale reading.
pub async fn serve(
    listener: UnixListener,
    service: Arc<HostFactsService>,
    token: Arc<HostFactsToken>,
) {
    loop {
        let Ok((stream, _peer)) = listener.accept().await else {
            break;
        };
        let service = Arc::clone(&service);
        let token = Arc::clone(&token);
        tokio::spawn(async move {
            handle_connection(stream, service, &token).await;
        });
    }
}

async fn handle_connection(
    mut stream: UnixStream,
    service: Arc<HostFactsService>,
    token: &HostFactsToken,
) {
    let auth = match read_frame_bytes(&mut stream).await {
        Ok(body) => serde_json::from_slice::<AuthFrame>(&body),
        Err(FrameReadError::Closed) => return,
        Err(FrameReadError::TooLarge { size }) => {
            let error = HostFactsError::FrameTooLarge {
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
                error: HostFactsError::Unauthorized,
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
                let error = HostFactsError::FrameTooLarge {
                    size,
                    limit: MAX_FRAME_BYTES,
                };
                let _ = write_frame(&mut stream, &HostFactsResponse::Error { error }).await;
                return;
            }
            Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => {
                if write_frame(&mut stream, &HostFactsResponse::Error { error })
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
                if write_frame(&mut stream, &HostFactsResponse::Error { error })
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
        };
        let response = match request.op {
            HostFactsOp::Facts => match service.facts().await {
                Ok(facts) => HostFactsResponse::Facts { facts },
                Err(error) => HostFactsResponse::Error { error },
            },
        };
        if write_frame(&mut stream, &response).await.is_err() {
            return;
        }
    }
}

/// A typed client for the host facts service's Unix socket.
pub struct HostFactsClient {
    stream: UnixStream,
}

impl HostFactsClient {
    /// Connect to the host facts socket and authenticate with `token`.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unauthorized`] for a wrong token and
    /// [`HostFactsError::Io`] when the socket cannot be reached.
    pub async fn connect(
        path: impl AsRef<Path>,
        token: Arc<HostFactsToken>,
    ) -> Result<Self, HostFactsError> {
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

    /// Read the selected host facts.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unavailable`] when the service cannot read
    /// the host, or the transport failure when the stream breaks.
    pub async fn facts(&mut self) -> Result<HostFacts, HostFactsError> {
        write_frame(&mut self.stream, &HostFactsRequest::facts()).await?;
        match read_message::<HostFactsResponse>(&mut self.stream).await? {
            HostFactsResponse::Facts { facts } => Ok(facts),
            HostFactsResponse::Error { error } => Err(error),
        }
    }
}
