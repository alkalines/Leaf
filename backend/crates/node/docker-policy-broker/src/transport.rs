//! A minimal HTTP/1.1 Docker client over the Docker Unix socket.
//!
//! The transport is deliberately narrow: it connects to one Unix socket, sends
//! one validated request with `Connection: close`, and parses a single
//! response with either `Content-Length`, chunked encoding, or end-of-stream
//! framing. It never opens a TCP connection.

use async_trait::async_trait;
use serde_json::Value;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

use crate::error::BrokerError;
use crate::protocol::DockerResponse;
use crate::service::DockerTransport;

/// The Docker Unix-socket transport.
#[derive(Debug, Clone)]
pub struct UnixDockerTransport {
    socket_path: PathBuf,
}

impl UnixDockerTransport {
    /// Build a transport for the Docker socket at `socket_path`.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Malformed`] when the path is not absolute or
    /// contains `..`.
    pub fn new(socket_path: impl Into<PathBuf>) -> Result<Self, BrokerError> {
        let socket_path = socket_path.into();
        if !socket_path.is_absolute()
            || socket_path
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(BrokerError::Malformed {
                field: "socket_path".to_owned(),
                reason: "must be an absolute path without `..`".to_owned(),
            });
        }
        Ok(Self { socket_path })
    }

    /// The Docker socket path.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }
}

#[async_trait]
impl DockerTransport for UnixDockerTransport {
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<DockerResponse, BrokerError> {
        let mut stream = UnixStream::connect(&self.socket_path)
            .await
            .map_err(|error| BrokerError::Unavailable {
                reason: format!("cannot reach the Docker socket: {error}"),
            })?;
        let payload = match &body {
            Some(value) => serde_json::to_vec(value).map_err(|error| BrokerError::Protocol {
                message: format!("cannot encode request body: {error}"),
            })?,
            None => Vec::new(),
        };
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: docker\r\nAccept: application/json\r\nConnection: close\r\n"
        );
        if body.is_some() || method == "POST" || method == "DELETE" {
            write!(
                head,
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            )
            .map_err(|_| protocol("cannot encode request head"))?;
        }
        head.push_str("\r\n");
        write_all(&mut stream, head.as_bytes()).await?;
        if !payload.is_empty() {
            write_all(&mut stream, &payload).await?;
        }
        stream.flush().await.map_err(|error| io_error(&error))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .map_err(|error| io_error(&error))?;
        parse_response(&raw)
    }
}

fn io_error(error: &std::io::Error) -> BrokerError {
    BrokerError::Io {
        message: error.to_string(),
    }
}

async fn write_all(stream: &mut UnixStream, bytes: &[u8]) -> Result<(), BrokerError> {
    stream
        .write_all(bytes)
        .await
        .map_err(|error| io_error(&error))
}

fn protocol(message: &str) -> BrokerError {
    BrokerError::Protocol {
        message: message.to_owned(),
    }
}

fn parse_response(raw: &[u8]) -> Result<DockerResponse, BrokerError> {
    let Some(header_end) = find(raw, b"\r\n\r\n") else {
        return Err(protocol("Docker response has no header terminator"));
    };
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| protocol("Docker response has no status line"))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| protocol("Docker status line has no status code"))?
        .parse::<u16>()
        .map_err(|_| protocol("Docker status code is invalid"))?;

    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
            chunked = true;
        } else if name == "content-length" {
            content_length = Some(
                value
                    .parse::<usize>()
                    .map_err(|_| protocol("Docker content length is invalid"))?,
            );
        }
    }

    let body_bytes = &raw[header_end + 4..];
    let body = if chunked {
        decode_chunked(body_bytes)?
    } else if let Some(length) = content_length {
        body_bytes.get(..length).unwrap_or(body_bytes).to_vec()
    } else {
        body_bytes.to_vec()
    };
    Ok(DockerResponse {
        status,
        body: decode_body(&body),
    })
}

fn decode_body(body: &[u8]) -> Value {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Value::Null;
    }
    serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, BrokerError> {
    let mut decoded = Vec::new();
    loop {
        let Some(line_end) = find(data, b"\r\n") else {
            return Err(protocol("chunked Docker response is truncated"));
        };
        let line = std::str::from_utf8(&data[..line_end])
            .map_err(|_| protocol("chunked Docker response has a non-UTF-8 size line"))?;
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| protocol("chunked Docker response has an invalid chunk size"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        let Some(chunk) = data.get(..size) else {
            return Err(protocol("chunked Docker response is truncated"));
        };
        decoded.extend_from_slice(chunk);
        let Some(rest) = data.get(size + 2..) else {
            return Err(protocol("chunked Docker response is truncated"));
        };
        data = rest;
    }
    Ok(decoded)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
