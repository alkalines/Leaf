//! Authenticated Unix-socket IPC for the Docker policy broker.
//!
//! There is no TCP listener in this crate. Each connection authenticates with
//! the node-local broker token before any request is read; every frame is a
//! 4-byte big-endian length followed by JSON, bounded to [`MAX_FRAME_BYTES`].

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::error::BrokerError;
use crate::protocol::{DockerRequest, DockerResponse};
use crate::service::DockerPolicyBroker;

/// Maximum size of one JSON frame, in bytes.
pub const MAX_FRAME_BYTES: usize = 256 * 1024;

/// Environment variable that carries the node-local broker token.
pub const TOKEN_ENV: &str = "LEAF_DOCKER_POLICY_BROKER_TOKEN";

/// The node-local secret that authenticates IPC callers.
#[derive(Clone)]
pub struct BrokerToken(Arc<str>);

impl BrokerToken {
    /// Build a token from the caller-supplied secret.
    #[must_use]
    pub fn new(token: impl Into<Arc<str>>) -> Self {
        Self(token.into())
    }

    /// Read the token from [`TOKEN_ENV`].
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Unauthorized`] when the variable is missing or
    /// empty.
    pub fn from_env() -> Result<Self, BrokerError> {
        let token = std::env::var(TOKEN_ENV).map_err(|_| BrokerError::Unauthorized)?;
        if token.is_empty() {
            return Err(BrokerError::Unauthorized);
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

impl fmt::Debug for BrokerToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BrokerToken([redacted])")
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
    Denied { error: BrokerError },
}

#[derive(Serialize, serde::Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
enum IpcResponse {
    Response { response: DockerResponse },
    Error { error: BrokerError },
}

enum FrameReadError {
    Closed,
    TooLarge { size: usize },
    Invalid(BrokerError),
    Io(BrokerError),
}

fn io_error(error: &std::io::Error) -> BrokerError {
    BrokerError::Io {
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
        return Err(FrameReadError::Invalid(BrokerError::Protocol {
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

async fn write_frame<T: Serialize>(stream: &mut UnixStream, value: &T) -> Result<(), BrokerError> {
    let body = serde_json::to_vec(value).map_err(|error| BrokerError::Protocol {
        message: format!("cannot encode frame: {error}"),
    })?;
    let size = u32::try_from(body.len()).map_err(|_| BrokerError::FrameTooLarge {
        size: body.len(),
        limit: MAX_FRAME_BYTES,
    })?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(BrokerError::FrameTooLarge {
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

async fn read_message<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T, BrokerError> {
    match read_frame_bytes(stream).await {
        Ok(body) => serde_json::from_slice(&body).map_err(|error| BrokerError::Protocol {
            message: format!("invalid message: {error}"),
        }),
        Err(FrameReadError::Closed) => Err(BrokerError::Protocol {
            message: "connection closed".to_owned(),
        }),
        Err(FrameReadError::TooLarge { size }) => Err(BrokerError::FrameTooLarge {
            size,
            limit: MAX_FRAME_BYTES,
        }),
        Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => Err(error),
    }
}

fn deserialize_request(body: &[u8]) -> Result<DockerRequest, BrokerError> {
    serde_json::from_slice::<DockerRequest>(body).map_err(|error| {
        let message = error.to_string();
        match unknown_field_name(&message) {
            Some(field) => BrokerError::Refused {
                field,
                reason: "field is not part of the broker protocol".to_owned(),
            },
            None => BrokerError::Malformed {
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

/// Serve broker requests over a Unix socket until the listener fails.
///
/// Each connection authenticates with `token` before any request is read.
/// Concurrent connections are handled independently.
pub async fn serve(
    listener: UnixListener,
    broker: Arc<DockerPolicyBroker>,
    token: Arc<BrokerToken>,
) {
    loop {
        let Ok((stream, _peer)) = listener.accept().await else {
            break;
        };
        let broker = Arc::clone(&broker);
        let token = Arc::clone(&token);
        tokio::spawn(async move {
            handle_connection(stream, &broker, &token).await;
        });
    }
}

async fn handle_connection(
    mut stream: UnixStream,
    broker: &DockerPolicyBroker,
    token: &BrokerToken,
) {
    let auth = match read_frame_bytes(&mut stream).await {
        Ok(body) => serde_json::from_slice::<AuthFrame>(&body),
        Err(FrameReadError::Closed) => return,
        Err(FrameReadError::TooLarge { size }) => {
            let error = BrokerError::FrameTooLarge {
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
                error: BrokerError::Unauthorized,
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
                let error = BrokerError::FrameTooLarge {
                    size,
                    limit: MAX_FRAME_BYTES,
                };
                let _ = write_frame(&mut stream, &IpcResponse::Error { error }).await;
                return;
            }
            Err(FrameReadError::Invalid(error) | FrameReadError::Io(error)) => {
                if write_frame(&mut stream, &IpcResponse::Error { error })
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
                if write_frame(&mut stream, &IpcResponse::Error { error })
                    .await
                    .is_err()
                {
                    return;
                }
                continue;
            }
        };
        let response = match broker.handle(request).await {
            Ok(response) => IpcResponse::Response { response },
            Err(error) => IpcResponse::Error { error },
        };
        if write_frame(&mut stream, &response).await.is_err() {
            return;
        }
    }
}

/// A typed client for the Docker policy broker's Unix socket.
pub struct DockerPolicyBrokerClient {
    stream: UnixStream,
}

impl DockerPolicyBrokerClient {
    /// Connect to the broker socket and authenticate with `token`.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Unauthorized`] for a wrong token and
    /// [`BrokerError::Io`] when the socket cannot be reached.
    pub async fn connect(
        path: impl AsRef<Path>,
        token: Arc<BrokerToken>,
    ) -> Result<Self, BrokerError> {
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

    /// Send one Docker request and return the broker's response.
    ///
    /// # Errors
    ///
    /// Returns the broker's structured refusal or transport error.
    pub async fn send(&mut self, request: DockerRequest) -> Result<DockerResponse, BrokerError> {
        write_frame(&mut self.stream, &request).await?;
        let response: IpcResponse = read_message(&mut self.stream).await?;
        match response {
            IpcResponse::Response { response } => Ok(response),
            IpcResponse::Error { error } => Err(error),
        }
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
