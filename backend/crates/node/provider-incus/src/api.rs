//! `IncusApi`: the Incus REST calls the agent makes, behind one struct.
//!
//! The generated `incus-client` crate is used only inside this module, so a
//! future client is a local change. The transport is a trait, so the provider's
//! contract suite runs over a fake and only the real client touches the socket.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;

/// A failure talking to Incus.
#[derive(Debug, thiserror::Error)]
pub enum IncusError {
    /// Incus answered with an error.
    #[error("incus answered {status}: {detail}")]
    Refused {
        /// The HTTP status.
        status: u16,
        /// What Incus said.
        detail: String,
    },
    /// The daemon is unreachable, or the answer was unreadable.
    #[error("incus is unreachable: {0}")]
    Transport(String),
}

/// The state Incus reports for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IncusStatus {
    /// Being created.
    Creating,
    /// Powered on.
    Running,
    /// Powered off.
    Stopped,
    /// Failing or failed.
    Error,
    /// Being removed.
    Deleting,
}

/// One instance as Incus reports it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IncusInstance {
    /// The instance's name, which is its id on the node.
    pub name: String,
    /// Its current state.
    pub status: IncusStatus,
}

/// One operation Incus started, which the caller waits on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IncusOperation {
    /// The operation's id, the last segment of its URL.
    pub id: String,
}

/// What a create asks Incus for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncusCreate {
    /// The instance's name.
    pub name: String,
    /// Whether it is a container or a virtual machine.
    pub kind: IncusKind,
    /// The image to start from, e.g. `images:alpine/3.22`.
    pub image: String,
    /// Cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
}

/// The two instance kinds Incus serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncusKind {
    /// A container.
    Container,
    /// A virtual machine.
    VirtualMachine,
}

impl IncusKind {
    /// The word Incus uses for this kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Container => "container",
            Self::VirtualMachine => "virtual-machine",
        }
    }
}

/// Incus' transport: one request, one answer.
#[async_trait]
pub trait IncusTransport: Send + Sync {
    /// Create an instance and return the operation to wait on.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError>;

    /// Wait for an operation to finish.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when the operation fails or cannot be read.
    async fn wait(&self, operation: &str) -> Result<(), IncusError>;

    /// Read one instance.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError>;

    /// Start or stop an instance.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn set_state(&self, name: &str, action: &str) -> Result<IncusOperation, IncusError>;

    /// Remove an instance.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn delete(&self, name: &str) -> Result<IncusOperation, IncusError>;

    /// Perform one arbitrary REST call against Incus and return its JSON body.
    ///
    /// The parity operations (media, storage, lifecycle, network) use the
    /// daemon's REST surface directly; a transport that does not implement
    /// them answers `501` so the provider can report the operation unsupported.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn request(
        &self,
        _method: &str,
        _path: &str,
        _body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        Err(IncusError::Refused {
            status: 501,
            detail: "the transport does not serve this operation".to_owned(),
        })
    }

    /// Perform one REST call and return the raw body text, for endpoints that
    /// serve plain text (instance log files).
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn request_text(&self, _method: &str, _path: &str) -> Result<String, IncusError> {
        Err(IncusError::Refused {
            status: 501,
            detail: "the transport does not serve text responses".to_owned(),
        })
    }
}

/// A create, as the transport sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncusCreateRequest {
    /// The instance's name.
    pub name: String,
    /// `container` or `virtual-machine`.
    pub kind: String,
    /// The image source.
    pub image: String,
    /// Cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
}

/// The agent's view of the Incus daemon.
#[derive(Clone)]
pub struct IncusApi {
    transport: Arc<dyn IncusTransport>,
}

impl IncusApi {
    /// Build the API over a transport.
    #[must_use]
    pub fn new(transport: Arc<dyn IncusTransport>) -> Self {
        Self { transport }
    }

    /// Create an instance and wait for it, reporting progress as it goes.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn create(&self, request: IncusCreate) -> Result<IncusOperation, IncusError> {
        let operation = self
            .transport
            .create(&IncusCreateRequest {
                name: request.name,
                kind: request.kind.as_str().to_owned(),
                image: request.image,
                cores: request.cores,
                memory_mb: request.memory_mb,
                disk_gb: request.disk_gb,
            })
            .await?;
        self.transport.wait(&operation.id).await?;

        Ok(operation)
    }

    /// Read one instance.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        self.transport.get(name).await
    }

    /// Start an instance and wait.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn start(&self, name: &str) -> Result<(), IncusError> {
        let operation = self.transport.set_state(name, "start").await?;
        self.transport.wait(&operation.id).await
    }

    /// Stop an instance and wait.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn stop(&self, name: &str) -> Result<(), IncusError> {
        let operation = self.transport.set_state(name, "stop").await?;
        self.transport.wait(&operation.id).await
    }

    /// Stop an instance without waiting for the guest to cooperate.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached, or when
    /// the operation fails.
    pub async fn force_stop(&self, name: &str) -> Result<(), IncusError> {
        self.request(
            "PUT",
            &format!("/instances/{name}/state"),
            Some(serde_json::json!({ "action": "stop", "force": true })),
        )
        .await
        .map(|_| ())
    }

    /// Restart an instance and wait.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn restart(&self, name: &str) -> Result<(), IncusError> {
        let operation = self.transport.set_state(name, "restart").await?;
        self.transport.wait(&operation.id).await
    }

    /// Remove an instance and wait.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn delete(&self, name: &str) -> Result<(), IncusError> {
        let operation = self.transport.delete(name).await?;
        self.transport.wait(&operation.id).await
    }

    /// Perform one REST call and wait for the operation when the answer carries one.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached, or when
    /// the operation fails.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        let response = self.transport.request(method, path, body).await?;
        // Websocket operations (console, migration pull) only finish once a
        // client connects; waiting on them here would block forever.
        let websocket_class = response
            .pointer("/metadata/class")
            .and_then(serde_json::Value::as_str)
            == Some("websocket");
        if !websocket_class
            && let Some(url) = response
                .get("operation")
                .and_then(serde_json::Value::as_str)
                .filter(|url| !url.is_empty())
        {
            let id = url.rsplit('/').next().unwrap_or_default();
            self.transport.wait(id).await?;
        }
        Ok(response)
    }

    /// Perform one REST call that answers plain text.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn text(&self, method: &str, path: &str) -> Result<String, IncusError> {
        self.transport.request_text(method, path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A transport that answers from a table and records the calls.
    #[derive(Clone)]
    struct Fake {
        created: Arc<std::sync::Mutex<Vec<IncusCreateRequest>>>,
        states: Arc<std::sync::Mutex<Vec<(String, String)>>>,
        waited: Arc<std::sync::Mutex<Vec<String>>>,
        status: Arc<std::sync::Mutex<IncusStatus>>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                created: Arc::default(),
                states: Arc::default(),
                waited: Arc::default(),
                status: Arc::new(std::sync::Mutex::new(IncusStatus::Stopped)),
            }
        }
    }

    impl Fake {
        fn with_status(status: IncusStatus) -> Self {
            Self {
                status: Arc::new(std::sync::Mutex::new(status)),
                ..Self::default()
            }
        }
    }

    #[async_trait]
    impl IncusTransport for Fake {
        async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
            self.created
                .lock()
                .expect("not poisoned")
                .push(request.clone());

            Ok(IncusOperation {
                id: "op-create".to_owned(),
            })
        }

        async fn wait(&self, operation: &str) -> Result<(), IncusError> {
            self.waited
                .lock()
                .expect("not poisoned")
                .push(operation.to_owned());

            Ok(())
        }

        async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
            Ok(IncusInstance {
                name: name.to_owned(),
                status: *self.status.lock().expect("not poisoned"),
            })
        }

        async fn set_state(&self, name: &str, action: &str) -> Result<IncusOperation, IncusError> {
            self.states
                .lock()
                .expect("not poisoned")
                .push((name.to_owned(), action.to_owned()));

            Ok(IncusOperation {
                id: format!("op-{action}"),
            })
        }

        async fn delete(&self, _name: &str) -> Result<IncusOperation, IncusError> {
            Ok(IncusOperation {
                id: "op-delete".to_owned(),
            })
        }
    }

    #[tokio::test]
    async fn a_create_sends_the_kind_and_resources_and_waits() {
        let fake = Fake::default();
        let api = IncusApi::new(Arc::new(fake.clone()) as Arc<dyn IncusTransport>);

        api.create(IncusCreate {
            name: "leaf-b1".to_owned(),
            kind: IncusKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 2,
            memory_mb: 1024,
            disk_gb: 10,
        })
        .await
        .expect("created");

        let created = fake.created.lock().expect("not poisoned").clone();
        assert_eq!(created[0].name, "leaf-b1");
        assert_eq!(created[0].kind, "container");
        assert_eq!(created[0].cores, 2);
        assert_eq!(
            fake.waited.lock().expect("not poisoned").clone(),
            vec!["op-create".to_owned()],
            "the create waits for its operation"
        );
    }

    #[tokio::test]
    async fn a_virtual_machine_asks_for_the_right_kind() {
        let fake = Fake::default();
        let api = IncusApi::new(Arc::new(fake.clone()) as Arc<dyn IncusTransport>);

        api.create(IncusCreate {
            name: "leaf-vm".to_owned(),
            kind: IncusKind::VirtualMachine,
            image: "images:ubuntu/24.04".to_owned(),
            cores: 1,
            memory_mb: 512,
            disk_gb: 5,
        })
        .await
        .expect("created");

        assert_eq!(
            fake.created.lock().expect("not poisoned")[0].kind,
            "virtual-machine"
        );
    }

    #[tokio::test]
    async fn power_actions_send_the_word_incus_uses_and_wait() {
        let fake = Fake::default();
        let api = IncusApi::new(Arc::new(fake.clone()) as Arc<dyn IncusTransport>);

        api.stop("leaf-b1").await.expect("stopped");
        api.start("leaf-b1").await.expect("started");
        api.restart("leaf-b1").await.expect("restarted");

        assert_eq!(
            fake.states.lock().expect("not poisoned").clone(),
            vec![
                ("leaf-b1".to_owned(), "stop".to_owned()),
                ("leaf-b1".to_owned(), "start".to_owned()),
                ("leaf-b1".to_owned(), "restart".to_owned()),
            ]
        );
        assert_eq!(fake.waited.lock().expect("not poisoned").len(), 3);
    }

    #[tokio::test]
    async fn a_status_read_returns_what_incus_reports() {
        let fake = Fake::with_status(IncusStatus::Running);
        let api = IncusApi::new(Arc::new(fake) as Arc<dyn IncusTransport>);

        let instance = api.get("leaf-b1").await.expect("read");

        assert_eq!(instance.status, IncusStatus::Running);
    }
}
