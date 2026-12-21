//! `WingsClient`: the HTTP/WS calls the agent makes to the Wings fork.
//!
//! The fork answers on `127.0.0.1` with a token pair; everything it exposes is
//! wrapped here, so the rest of the crate never builds a URL or a header. The
//! transport is a trait, so the provider's contract suite runs over a fake and
//! the real client is the only thing that touches the network.

mod files;
mod network;
mod provider;

pub use files::UrlFetcher;
pub use network::{ContainerNetworkProvisioner, DockerCliNetworkProvisioner, create_args};
pub use provider::WingsProvider;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use agent_core::provider::{ConsoleInput, ConsoleSession};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::stream;
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use sha2::Sha256;
use tokio::sync::mpsc;

/// A failure talking to Wings.
#[derive(Debug, thiserror::Error)]
pub enum WingsError {
    /// The fork answered with an error status.
    #[error("wings answered {status}: {detail}")]
    Refused {
        /// The HTTP status.
        status: u16,
        /// What the fork said.
        detail: String,
    },
    /// The request never reached the fork, or the answer was unreadable.
    #[error("wings is unreachable: {0}")]
    Transport(String),
}

/// One server as the fork reports it through its HTTP API.
#[derive(Debug, Clone, Deserialize)]
pub struct WingsServerResponse {
    /// The environment state (`offline`, `starting`, `running`, `stopping`).
    #[serde(default)]
    pub state: String,
    /// Whether the server is suspended.
    #[serde(default)]
    pub is_suspended: bool,
    /// Current resource usage.
    #[serde(default)]
    pub utilization: WingsUtilization,
    /// The server configuration the fork holds.
    #[serde(default)]
    pub configuration: WingsConfiguration,
}

/// The resource usage block of the fork's server response.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WingsUtilization {
    /// CPU use, as a percentage of one core.
    #[serde(default)]
    pub cpu_absolute: f64,
    /// Memory in use, in bytes.
    #[serde(default)]
    pub memory_bytes: u64,
    /// Memory limit, in bytes.
    #[serde(default)]
    pub memory_limit_bytes: u64,
    /// Disk in use, in bytes.
    #[serde(default)]
    pub disk_bytes: u64,
    /// Network counters.
    #[serde(default)]
    pub network: WingsNetwork,
}

/// Network counters in the fork's utilization block.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WingsNetwork {
    /// Bytes received.
    #[serde(default)]
    pub rx_bytes: u64,
    /// Bytes transmitted.
    #[serde(default)]
    pub tx_bytes: u64,
}

/// The configuration block of the fork's server response.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WingsConfiguration {
    /// The server's uuid.
    #[serde(default)]
    pub uuid: String,
    /// The build limits.
    #[serde(default)]
    pub build: WingsBuild,
    /// The container settings.
    #[serde(default)]
    pub container: WingsContainer,
}

/// The build limits of the fork's server configuration.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WingsBuild {
    /// Memory limit in megabytes.
    #[serde(default)]
    pub memory_limit: u64,
}

/// The container settings of the fork's server configuration.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WingsContainer {
    /// The container image.
    #[serde(default)]
    pub image: String,
}

/// The fork's transport: one request, one answer, and a console socket.
///
/// Kept as a trait because the contract suite needs a fake and because a future
/// client (a socket, a different version) is then a local change.
#[async_trait]
pub trait WingsTransport: Send + Sync {
    /// Perform one request and return the response body.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError::Refused`] for an error status and
    /// [`WingsError::Transport`] when the request cannot be made.
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<String, WingsError>;

    /// Open the console websocket for one server.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the socket cannot be opened.
    async fn connect_websocket(&self, _uuid: &str) -> Result<Box<dyn WingsSocket>, WingsError> {
        Err(WingsError::Transport(
            "the transport cannot open a websocket".to_owned(),
        ))
    }

    /// The node token used to sign console websocket tokens.
    fn token(&self) -> String {
        String::new()
    }
}

/// A live console websocket before it is split into its two halves.
#[async_trait]
pub trait WingsSocket: Send {
    /// Send one text frame.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the frame cannot be written.
    async fn send(&mut self, text: String) -> Result<(), WingsError>;

    /// Read one text frame, or `None` when the socket closed.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the frame cannot be read.
    async fn recv(&mut self) -> Result<Option<String>, WingsError>;

    /// Split the socket so input and output can be handled concurrently.
    fn split(self: Box<Self>) -> (Box<dyn WingsSink>, Box<dyn WingsStream>);
}

/// The write half of a console websocket.
#[async_trait]
pub trait WingsSink: Send {
    /// Send one text frame.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the frame cannot be written.
    async fn send(&mut self, text: String) -> Result<(), WingsError>;
}

/// The read half of a console websocket.
#[async_trait]
pub trait WingsStream: Send {
    /// Read one text frame, or `None` when the socket closed.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the frame cannot be read.
    async fn recv(&mut self) -> Result<Option<String>, WingsError>;
}

/// The agent's view of the Wings fork.
#[derive(Clone)]
pub struct WingsClient {
    transport: Arc<dyn WingsTransport>,
}

impl WingsClient {
    /// Build a client over a transport.
    #[must_use]
    pub fn new(transport: Arc<dyn WingsTransport>) -> Self {
        Self { transport }
    }

    /// The servers the fork knows, which is how it reports what it is running.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork cannot be read.
    pub async fn servers(&self) -> Result<Vec<WingsServerResponse>, WingsError> {
        let body = self.transport.request("GET", "/api/servers", None).await?;
        serde_json::from_str(&body).map_err(|error| WingsError::Transport(error.to_string()))
    }

    /// One server as the fork reports it.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork cannot be read.
    pub async fn server(&self, uuid: &str) -> Result<WingsServerResponse, WingsError> {
        let body = self
            .transport
            .request("GET", &format!("/api/servers/{uuid}"), None)
            .await?;
        serde_json::from_str(&body).map_err(|error| WingsError::Transport(error.to_string()))
    }

    /// Create a server, which the fork starts from the configuration the shim
    /// already holds.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn create(&self, uuid: &str, start_on_completion: bool) -> Result<(), WingsError> {
        let body = serde_json::json!({
            "uuid": uuid,
            "start_on_completion": start_on_completion,
        })
        .to_string();
        self.transport
            .request("POST", "/api/servers", Some(&body))
            .await
            .map(|_| ())
    }

    /// Remove a server.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn delete(&self, uuid: &str) -> Result<(), WingsError> {
        self.transport
            .request("DELETE", &format!("/api/servers/{uuid}"), None)
            .await
            .map(|_| ())
    }

    /// Send a power signal: `start`, `stop`, `restart` or `kill`.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn power(&self, uuid: &str, signal: &str) -> Result<(), WingsError> {
        let body = serde_json::json!({
            "action": signal,
            "wait_seconds": 30,
        })
        .to_string();
        self.transport
            .request("POST", &format!("/api/servers/{uuid}/power"), Some(&body))
            .await
            .map(|_| ())
    }

    /// Re-run the server's installation script.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn reinstall(&self, uuid: &str) -> Result<(), WingsError> {
        self.transport
            .request("POST", &format!("/api/servers/{uuid}/reinstall"), None)
            .await
            .map(|_| ())
    }

    /// Ask the fork to re-fetch the server configuration from the shim and
    /// apply its limits.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn sync(&self, uuid: &str) -> Result<(), WingsError> {
        self.transport
            .request("POST", &format!("/api/servers/{uuid}/sync"), None)
            .await
            .map(|_| ())
    }

    /// Start a backup of one server.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn start_backup(
        &self,
        uuid: &str,
        backup_id: &str,
        adapter: &str,
        ignore: &str,
        pelican_config: serde_json::Value,
    ) -> Result<(), WingsError> {
        let body = serde_json::json!({
            "adapter": adapter,
            "uuid": backup_id,
            "ignore": ignore,
            "pelican_config": pelican_config,
        })
        .to_string();
        self.transport
            .request("POST", &format!("/api/servers/{uuid}/backup"), Some(&body))
            .await
            .map(|_| ())
    }

    /// Ask the fork to restore one backup into a server.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn restore_backup(
        &self,
        uuid: &str,
        backup_id: &str,
        adapter: &str,
        truncate: bool,
        download_url: &str,
        source_server: Option<&str>,
    ) -> Result<(), WingsError> {
        let mut body = serde_json::json!({
            "adapter": adapter,
            "truncate_directory": truncate,
            "download_url": download_url,
        });
        if let Some(source) = source_server {
            body["source_server"] = serde_json::Value::String(source.to_owned());
        }
        self.transport
            .request(
                "POST",
                &format!("/api/servers/{uuid}/backup/{backup_id}/restore"),
                Some(&body.to_string()),
            )
            .await
            .map(|_| ())
    }

    /// Delete a node-local backup from the fork.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn delete_backup(&self, uuid: &str, backup_id: &str) -> Result<(), WingsError> {
        self.transport
            .request(
                "DELETE",
                &format!("/api/servers/{uuid}/backup/{backup_id}"),
                None,
            )
            .await
            .map(|_| ())
    }

    /// Open a console session over the fork's websocket.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the socket cannot be opened or authenticated.
    pub async fn console(&self, uuid: &str) -> Result<ConsoleSession, WingsError> {
        let token = self.transport.token();
        let jwt = sign_websocket_token(&token, uuid)?;
        let mut socket = self.transport.connect_websocket(uuid).await?;

        let auth = serde_json::json!({
            "event": "auth",
            "args": [jwt],
        })
        .to_string();
        socket.send(auth).await?;

        loop {
            match socket.recv().await? {
                Some(text) => {
                    let Some(event) = parse_event(&text) else {
                        continue;
                    };
                    if event.event == "auth success" {
                        break;
                    }
                    if event.event == "jwt error" || event.event == "daemon error" {
                        return Err(WingsError::Refused {
                            status: 401,
                            detail: event.args.join(" "),
                        });
                    }
                }
                None => {
                    return Err(WingsError::Transport(
                        "wings closed the console before authenticating".to_owned(),
                    ));
                }
            }
        }

        // The fork only streams live output after auth; ask for its buffered
        // log lines so an already-running server does not open to a blank
        // console.
        let history = serde_json::json!({
            "event": "send logs",
            "args": [],
        })
        .to_string();
        socket.send(history).await?;

        let (mut sink, mut receiver_stream) = socket.split();
        let (input, mut receiver) = mpsc::channel::<ConsoleInput>(16);
        let (output_tx, output_rx) = mpsc::channel::<Vec<u8>>(64);

        tokio::spawn(async move {
            let mut buffer: Vec<u8> = Vec::new();
            loop {
                tokio::select! {
                    message = receiver.recv() => {
                        match message {
                            Some(ConsoleInput::Data(bytes)) => {
                                buffer.extend_from_slice(&bytes);
                                while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
                                    let mut line: Vec<u8> = buffer.drain(..=position).collect();
                                    line.pop();
                                    if line.last() == Some(&b'\r') {
                                        line.pop();
                                    }
                                    let command = String::from_utf8_lossy(&line).into_owned();
                                    if command.is_empty() {
                                        continue;
                                    }
                                    let payload = serde_json::json!({
                                        "event": "send command",
                                        "args": [command],
                                    })
                                    .to_string();
                                    if sink.send(payload).await.is_err() {
                                        return;
                                    }
                                }
                            }
                            Some(ConsoleInput::Resize { .. }) => {}
                            None => return,
                        }
                    }
                    incoming = receiver_stream.recv() => {
                        match incoming {
                            Ok(Some(text)) => {
                                if let Some(chunk) = console_chunk(&text)
                                    && output_tx.send(chunk).await.is_err()
                                {
                                    return;
                                }
                            }
                            Ok(None) | Err(_) => return,
                        }
                    }
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output_rx, |mut receiver| async move {
                receiver.recv().await.map(|bytes| (bytes, receiver))
            })),
            input,
        })
    }
}

/// One websocket event from Wings.
#[derive(Debug, Deserialize)]
struct WingsEvent {
    #[serde(default)]
    event: String,
    #[serde(default)]
    args: Vec<String>,
}

fn parse_event(text: &str) -> Option<WingsEvent> {
    serde_json::from_str(text).ok()
}

/// Turn a console output event into terminal-ready bytes.
fn console_chunk(text: &str) -> Option<Vec<u8>> {
    let event = parse_event(text)?;
    if event.event != "console output" {
        return None;
    }
    let line = event.args.first()?;
    let mut bytes = line.as_bytes().to_vec();
    if !line.ends_with('\n') {
        bytes.extend_from_slice(b"\r\n");
    }
    Some(bytes)
}

/// Sign the short-lived token the fork expects on its console websocket.
fn sign_websocket_token(secret: &str, server_uuid: &str) -> Result<String, WingsError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let header = serde_json::json!({ "alg": "HS256", "typ": "JWT" });
    let payload = serde_json::json!({
        "iat": now + 2,
        "exp": now + 600,
        "scope": "websocket",
        "user_uuid": "00000000-0000-4000-8000-000000000001",
        "server_uuid": server_uuid,
        "permissions": [
            "websocket.connect",
            "control.console",
            "control.start",
            "control.stop",
            "control.restart",
            "admin.websocket.errors",
            "admin.websocket.install",
            "admin.websocket.transfer",
            "backup.read",
        ],
    });
    let header =
        serde_json::to_vec(&header).map_err(|error| WingsError::Transport(error.to_string()))?;
    let payload =
        serde_json::to_vec(&payload).map_err(|error| WingsError::Transport(error.to_string()))?;
    let signing = format!("{}.{}", base64_url(&header), base64_url(&payload));

    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|error| WingsError::Transport(error.to_string()))?;
    mac.update(signing.as_bytes());
    let signature = mac.finalize().into_bytes();

    Ok(format!("{signing}.{}", base64_url(signature.as_slice())))
}

fn base64_url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One registered answer: a request key and what it returns.
    type Answer = (String, Result<String, WingsError>);

    /// One request the fake saw: method, path, body.
    type Seen = (String, String, Option<String>);

    /// The answers a test registered, shared so the client can take the fake.
    type Answers = Arc<std::sync::Mutex<Vec<Answer>>>;

    /// The requests the fake saw.
    type SeenLog = Arc<std::sync::Mutex<Vec<Seen>>>;

    /// A transport that answers from a fixed table and records what it saw.
    #[derive(Default, Clone)]
    struct Fake {
        answers: Answers,
        seen: SeenLog,
    }

    impl Fake {
        fn on(self, method: &str, path: &str, answer: &str) -> Self {
            self.answers
                .lock()
                .expect("not poisoned")
                .push((format!("{method} {path}"), Ok(answer.to_owned())));
            self
        }

        fn seen(&self) -> Vec<(String, String, Option<String>)> {
            self.seen.lock().expect("not poisoned").clone()
        }
    }

    #[async_trait]
    impl WingsTransport for Fake {
        async fn request(
            &self,
            method: &str,
            path: &str,
            body: Option<&str>,
        ) -> Result<String, WingsError> {
            self.seen.lock().expect("not poisoned").push((
                method.to_owned(),
                path.to_owned(),
                body.map(str::to_owned),
            ));

            let answers = self.answers.lock().expect("not poisoned");
            let key = format!("{method} {path}");

            match answers.iter().find(|(candidate, _)| candidate == &key) {
                Some((_, Ok(answer))) => Ok(answer.clone()),
                Some((_, Err(error))) => Err(WingsError::Transport(error.to_string())),
                None => Err(WingsError::Transport(format!("no answer for {key}"))),
            }
        }
    }

    #[tokio::test]
    async fn the_server_list_is_read() {
        let fake = Fake::default().on(
            "GET",
            "/api/servers",
            r#"[{ "state": "running", "configuration": { "uuid": "b1" } }]"#,
        );
        let client = WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>);

        let servers = client.servers().await.expect("the list");

        assert_eq!(servers[0].configuration.uuid, "b1");
        assert_eq!(servers[0].state, "running");
    }

    #[tokio::test]
    async fn a_power_action_sends_the_signal() {
        let fake = Fake::default().on("POST", "/api/servers/b1/power", "{}");
        let client = WingsClient::new(Arc::new(fake.clone()) as Arc<dyn WingsTransport>);

        client.power("b1", "start").await.expect("accepted");

        let seen = fake.seen();
        assert_eq!(seen[0].0, "POST");
        assert_eq!(seen[0].1, "/api/servers/b1/power");
        let body: serde_json::Value =
            serde_json::from_str(seen[0].2.as_deref().expect("a body")).expect("json");
        assert_eq!(body["action"], "start");
        assert_eq!(body["wait_seconds"], 30);
    }

    #[tokio::test]
    async fn one_server_is_read() {
        let fake = Fake::default().on(
            "GET",
            "/api/servers/b1",
            r#"{
                "state": "running",
                "utilization": {
                    "cpu_absolute": 12.5,
                    "memory_bytes": 1024,
                    "disk_bytes": 2048
                },
                "configuration": { "uuid": "b1", "build": { "memory_limit": 512 } }
            }"#,
        );
        let client = WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>);

        let server = client.server("b1").await.expect("server");

        assert_eq!(server.state, "running");
        assert_eq!(server.utilization.cpu_absolute, 12.5);
        assert_eq!(server.utilization.memory_bytes, 1024);
        assert_eq!(server.configuration.build.memory_limit, 512);
    }

    #[tokio::test]
    async fn create_sends_the_uuid_and_start_flag() {
        let fake = Fake::default().on("POST", "/api/servers", "{}");
        let client = WingsClient::new(Arc::new(fake.clone()) as Arc<dyn WingsTransport>);

        client.create("b1", true).await.expect("created");

        let seen = fake.seen();
        assert_eq!(seen[0].1, "/api/servers");
        let body: serde_json::Value =
            serde_json::from_str(seen[0].2.as_deref().expect("a body")).expect("json");
        assert_eq!(body["uuid"], "b1");
        assert_eq!(body["start_on_completion"], true);
    }

    #[test]
    fn the_console_token_is_signed_with_the_node_token() {
        let token = sign_websocket_token("secret", "b1").expect("signs");
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);

        let payload = URL_SAFE_NO_PAD.decode(parts[1]).expect("a base64 payload");
        let payload: serde_json::Value = serde_json::from_slice(&payload).expect("json");
        assert_eq!(payload["server_uuid"], "b1");
        assert_eq!(payload["scope"], "websocket");
        assert!(
            payload["permissions"]
                .as_array()
                .is_some_and(|permissions| permissions.iter().any(|p| p == "websocket.connect"))
        );

        let mut mac = Hmac::<Sha256>::new_from_slice(b"secret").expect("key");
        mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
        let expected = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        assert_eq!(parts[2], expected);
    }
}
