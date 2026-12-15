//! `WingsClient`: the HTTP/WS calls the agent makes to the Wings fork.
//!
//! The fork answers on `127.0.0.1` with a token pair; everything it exposes is
//! wrapped here, so the rest of the crate never builds a URL or a header. The
//! transport is a trait, so the provider's contract suite runs over a fake and
//! the real client is the only thing that touches the network.

mod provider;

pub use provider::WingsProvider;

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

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

/// One server as the fork reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingsServer {
    /// The server's uuid.
    pub uuid: String,
    /// Whether the process is running.
    pub running: bool,
}

/// What the fork reports for one server's resource usage.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct WingsStats {
    /// CPU use, as a percentage of one core.
    pub cpu_percent: f64,
    /// Memory in use, in bytes.
    pub memory_bytes: u64,
    /// Disk in use, in bytes.
    pub disk_bytes: u64,
}

/// The fork's transport: one request, one answer.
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
    pub async fn servers(&self) -> Result<Vec<WingsServer>, WingsError> {
        let body = self.transport.request("GET", "/api/servers", None).await?;
        let servers: Vec<WingsServer> = serde_json::from_str(&body)
            .map_err(|error| WingsError::Transport(error.to_string()))?;

        Ok(servers)
    }

    /// One server's resource usage.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork cannot be read.
    pub async fn stats(&self, uuid: &str) -> Result<WingsStats, WingsError> {
        let body = self
            .transport
            .request("GET", &format!("/api/servers/{uuid}/stats"), None)
            .await?;
        let stats: WingsStats = serde_json::from_str(&body)
            .map_err(|error| WingsError::Transport(error.to_string()))?;

        Ok(stats)
    }

    /// Create a server, which the fork starts from the configuration it already
    /// holds.
    ///
    /// # Errors
    ///
    /// Returns [`WingsError`] when the fork refuses or cannot be reached.
    pub async fn create(&self, uuid: &str) -> Result<(), WingsError> {
        self.transport
            .request("POST", &format!("/api/servers/{uuid}"), Some("{}"))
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
        self.transport
            .request(
                "POST",
                &format!("/api/servers/{uuid}/power"),
                Some(&format!(r#"{{"action":"{signal}"}}"#)),
            )
            .await
            .map(|_| ())
    }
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
            r#"[{ "uuid": "b1", "running": true }]"#,
        );
        let client = WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>);

        let servers = client.servers().await.expect("the list");

        assert_eq!(servers[0].uuid, "b1");
        assert!(servers[0].running);
    }

    #[tokio::test]
    async fn a_power_action_sends_the_signal() {
        let fake = Fake::default().on("POST", "/api/servers/b1/power", "{}");
        let client = WingsClient::new(Arc::new(fake.clone()) as Arc<dyn WingsTransport>);

        client.power("b1", "start").await.expect("accepted");

        assert_eq!(
            fake.seen(),
            vec![(
                "POST".to_owned(),
                "/api/servers/b1/power".to_owned(),
                Some(r#"{"action":"start"}"#.to_owned()),
            )]
        );
    }

    #[tokio::test]
    async fn stats_are_read() {
        let fake = Fake::default().on(
            "GET",
            "/api/servers/b1/stats",
            r#"{ "cpu_percent": 12.5, "memory_bytes": 1024, "disk_bytes": 2048 }"#,
        );
        let client = WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>);

        let stats = client.stats("b1").await.expect("stats");

        assert_eq!(stats.cpu_percent, 12.5);
        assert_eq!(stats.memory_bytes, 1024);
    }
}
