//! `IncusApi`: the Incus REST calls the agent makes, behind one struct.
//!
//! The generated `incus-client` crate is used only inside this module, so a
//! future client is a local change. The transport is a trait, so the provider's
//! contract suite runs over a fake and only the real client touches the socket.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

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
    /// Starting.
    Starting,
    /// Powered on.
    Running,
    /// Stopping.
    Stopping,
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
    /// The memory the instance may use, in megabytes; zero when unset.
    pub memory_limit_mb: u64,
}

/// The live state Incus reports for one instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncusInstanceState {
    /// The instance's current status.
    pub status: IncusStatus,
    /// CPU time consumed so far, in nanoseconds.
    pub cpu_usage_ns: u64,
    /// Memory in use, in bytes.
    pub memory_usage_bytes: u64,
    /// Disk in use, in bytes.
    pub disk_usage_bytes: u64,
    /// Bytes received across the instance's non-loopback interfaces.
    pub rx_bytes: u64,
    /// Bytes transmitted across the instance's non-loopback interfaces.
    pub tx_bytes: u64,
    /// The first global IPv4 address on a non-loopback interface.
    pub guest_ip: Option<String>,
}

/// One operation Incus started, which the caller waits on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IncusOperation {
    /// The operation's id, the last segment of its URL.
    pub id: String,
}

/// The kind of entry the Incus file API reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncusFileKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
}

/// One file or directory as the Incus file API reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncusFileMeta {
    /// What kind of entry it is.
    pub kind: IncusFileKind,
    /// The octal mode text, for example `0644`.
    pub mode: String,
    /// Size in bytes; zero for directories.
    pub size_bytes: u64,
    /// Modification time in milliseconds since the Unix epoch.
    pub modified_at_unix_ms: i64,
}

/// A raw answer from the Incus file API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncusFileResponse {
    /// Response headers, keyed by lowercase name.
    pub headers: BTreeMap<String, String>,
    /// The raw response body.
    pub body: Vec<u8>,
}

/// One websocket connection opened through the Incus transport.
pub struct IncusWebSocket {
    /// Bytes the caller sends to the websocket.
    pub input: mpsc::Sender<Vec<u8>>,
    /// Bytes the websocket receives from the daemon.
    pub output: BoxStream<'static, Vec<u8>>,
}

/// The data and control websockets of one Incus console operation.
pub struct IncusConsole {
    /// The console data websocket.
    pub data: IncusWebSocket,
    /// The console control websocket, used for resize commands.
    pub control: IncusWebSocket,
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
    /// The storage pool holding the root disk.
    pub pool: String,
    /// The per-instance network the instance's `eth0` attaches to.
    pub network: Option<String>,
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

/// The image an instance starts from, as Incus resolves it.
///
/// A bare alias is a local one; `remote:alias` names the remote the node has to
/// fetch from, and the API wants that remote spelled out rather than its name.
pub(crate) fn image_source(image: &str) -> Value {
    let Some((remote, alias)) = image.split_once(':') else {
        return json!({ "type": "image", "alias": image });
    };

    match remote {
        "images" => json!({
            "type": "image",
            "alias": alias,
            "protocol": "simplestreams",
            "server": crate::catalog::IMAGES_SERVER,
        }),
        "ubuntu" => json!({
            "type": "image",
            "alias": alias,
            "protocol": "simplestreams",
            "server": "https://cloud-images.ubuntu.com/releases",
        }),
        // An unknown remote is left to Incus, which reports it by name.
        _ => json!({ "type": "image", "alias": alias, "server": remote }),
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
    /// Perform one raw request against the Incus file API and return the
    /// response headers and bytes.
    ///
    /// The file API answers raw bytes (or a JSON directory listing) instead of
    /// the standard JSON envelope, so it does not fit [`Self::request`].
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    async fn file_request(
        &self,
        _method: &str,
        _path: &str,
        _headers: &[(String, String)],
        _body: Option<Vec<u8>>,
    ) -> Result<IncusFileResponse, IncusError> {
        Err(IncusError::Refused {
            status: 501,
            detail: "the transport does not serve file requests".to_owned(),
        })
    }

    /// Open a websocket against the daemon's unix socket.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when the transport does not serve websockets or
    /// the handshake fails.
    async fn websocket(&self, _path: &str) -> Result<IncusWebSocket, IncusError> {
        Err(IncusError::Refused {
            status: 501,
            detail: "the transport does not serve websockets".to_owned(),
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
    /// The storage pool holding the root disk.
    pub pool: String,
    /// The per-instance network the instance's `eth0` attaches to.
    pub network: Option<String>,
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
                pool: request.pool,
                disk_gb: request.disk_gb,
                network: request.network,
            })
            .await?;
        self.transport.wait(&operation.id).await?;

        Ok(operation)
    }

    /// Ensure the per-instance bridge exists with a fixed subnet and DHCP range.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn ensure_network(
        &self,
        name: &str,
        gateway: Ipv4Addr,
        address: Ipv4Addr,
        gateway_v6: Ipv6Addr,
        address_v6: Ipv6Addr,
    ) -> Result<(), IncusError> {
        let body = json!({
            "name": name,
            "type": "bridge",
            "config": {
                "ipv4.address": format!("{gateway}/24"),
                "ipv4.nat": "false",
                "ipv4.dhcp.ranges": format!("{address}-{address}"),
                "ipv6.address": format!("{gateway_v6}/64"),
                "ipv6.nat": "false",
                "ipv6.dhcp": "true",
                "ipv6.dhcp.stateful": "true",
                "ipv6.dhcp.ranges": format!("{address_v6}-{address_v6}"),
            },
        });
        match self.request("POST", "/networks", Some(body)).await {
            Ok(_) | Err(IncusError::Refused { status: 409, .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Remove a per-instance bridge.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn delete_network(&self, name: &str) -> Result<(), IncusError> {
        self.request("DELETE", &format!("/networks/{name}"), None)
            .await
            .map(|_| ())
    }

    /// Read one instance.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        self.transport.get(name).await
    }

    /// Read one instance's live resource usage.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn state(&self, name: &str) -> Result<IncusInstanceState, IncusError> {
        let response = self
            .transport
            .request("GET", &format!("/instances/{name}/state"), None)
            .await?;
        let metadata = response.get("metadata").ok_or_else(|| {
            IncusError::Transport("the answer carries no instance state".to_owned())
        })?;
        let status = metadata
            .get("status")
            .and_then(serde_json::Value::as_str)
            .map_or(IncusStatus::Stopped, status_of);
        let cpu_usage_ns = metadata
            .pointer("/cpu/usage")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let memory_usage_bytes = metadata
            .pointer("/memory/usage")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let disk_usage_bytes = metadata
            .get("disk")
            .and_then(serde_json::Value::as_object)
            .map_or(0, |disks| {
                disks
                    .get("root")
                    .and_then(|disk| disk.get("usage"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_else(|| {
                        disks
                            .values()
                            .filter_map(|disk| {
                                disk.get("usage").and_then(serde_json::Value::as_u64)
                            })
                            .sum()
                    })
            });
        let (rx_bytes, tx_bytes) = metadata
            .get("network")
            .and_then(serde_json::Value::as_object)
            .map_or((0, 0), |network| {
                network
                    .iter()
                    .filter(|(name, _)| name.as_str() != "lo")
                    .fold((0_u64, 0_u64), |(rx, tx), (_, interface)| {
                        let counters = interface.get("counters");
                        (
                            rx.saturating_add(
                                counters
                                    .and_then(|counters| counters.get("bytes_received"))
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or(0),
                            ),
                            tx.saturating_add(
                                counters
                                    .and_then(|counters| counters.get("bytes_sent"))
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or(0),
                            ),
                        )
                    })
            });
        let guest_ip = guest_ip(metadata);

        Ok(IncusInstanceState {
            status,
            cpu_usage_ns,
            memory_usage_bytes,
            disk_usage_bytes,
            rx_bytes,
            tx_bytes,
            guest_ip,
        })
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

    /// The query string path for one file inside an instance.
    fn file_query(instance: &str, path: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(path.as_bytes()).collect();
        format!("/instances/{instance}/files?path={encoded}")
    }

    /// Open a console operation and connect its data and control websockets.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses the console request or a
    /// websocket cannot be opened.
    pub async fn console(
        &self,
        name: &str,
        width: u32,
        height: u32,
    ) -> Result<IncusConsole, IncusError> {
        let response = self
            .request(
                "POST",
                &format!("/instances/{name}/console"),
                Some(serde_json::json!({
                    "type": "console",
                    "width": width,
                    "height": height,
                })),
            )
            .await?;
        let operation = response
            .get("operation")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                IncusError::Transport("the console answer carries no operation".to_owned())
            })?;
        let operation = operation.rsplit('/').next().unwrap_or_default();
        let fds = response
            .pointer("/metadata/metadata/fds")
            .ok_or_else(|| IncusError::Transport("the console answer carries no fds".to_owned()))?;
        let data_secret = fds
            .get("0")
            .or_else(|| fds.get("data"))
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                IncusError::Transport("the console answer carries no data secret".to_owned())
            })?;
        let control_secret = fds
            .get("control")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                IncusError::Transport("the console answer carries no control secret".to_owned())
            })?;

        let data = self
            .transport
            .websocket(&format!(
                "/operations/{operation}/websocket?secret={data_secret}"
            ))
            .await?;
        let control = self
            .transport
            .websocket(&format!(
                "/operations/{operation}/websocket?secret={control_secret}"
            ))
            .await?;
        Ok(IncusConsole { data, control })
    }

    /// Read one file or list one directory through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_get(
        &self,
        instance: &str,
        path: &str,
    ) -> Result<(IncusFileMeta, Vec<u8>), IncusError> {
        let response = self
            .transport
            .file_request("GET", &Self::file_query(instance, path), &[], None)
            .await?;
        let mut meta = file_meta_from_headers(&response.headers);
        if meta.kind == IncusFileKind::File {
            meta.size_bytes = u64::try_from(response.body.len()).unwrap_or(u64::MAX);
        }
        Ok((meta, response.body))
    }

    /// Read the metadata of one entry through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_head(&self, instance: &str, path: &str) -> Result<IncusFileMeta, IncusError> {
        let response = self
            .transport
            .file_request("HEAD", &Self::file_query(instance, path), &[], None)
            .await?;
        Ok(file_meta_from_headers(&response.headers))
    }

    /// Create or overwrite one file through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_write(
        &self,
        instance: &str,
        path: &str,
        content: &[u8],
        mode: &str,
    ) -> Result<(), IncusError> {
        let headers = vec![
            ("X-Incus-type".to_owned(), "file".to_owned()),
            ("X-Incus-write".to_owned(), "overwrite".to_owned()),
            ("X-Incus-mode".to_owned(), mode.to_owned()),
        ];
        self.transport
            .file_request(
                "POST",
                &Self::file_query(instance, path),
                &headers,
                Some(content.to_vec()),
            )
            .await
            .map(|_| ())
    }

    /// Create one directory through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_mkdir(
        &self,
        instance: &str,
        path: &str,
        mode: &str,
    ) -> Result<(), IncusError> {
        let headers = vec![
            ("X-Incus-type".to_owned(), "directory".to_owned()),
            ("X-Incus-write".to_owned(), "overwrite".to_owned()),
            ("X-Incus-mode".to_owned(), mode.to_owned()),
        ];
        self.transport
            .file_request("POST", &Self::file_query(instance, path), &headers, None)
            .await
            .map(|_| ())
    }

    /// Create one symbolic link through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_symlink(
        &self,
        instance: &str,
        path: &str,
        target: &str,
    ) -> Result<(), IncusError> {
        let headers = vec![
            ("X-Incus-type".to_owned(), "symlink".to_owned()),
            ("X-Incus-write".to_owned(), "overwrite".to_owned()),
        ];
        self.transport
            .file_request(
                "POST",
                &Self::file_query(instance, path),
                &headers,
                Some(target.as_bytes().to_vec()),
            )
            .await
            .map(|_| ())
    }

    /// Delete one entry and its contents through the file API.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn file_delete(&self, instance: &str, path: &str) -> Result<(), IncusError> {
        let headers = vec![("X-Incus-force".to_owned(), "true".to_owned())];
        self.transport
            .file_request("DELETE", &Self::file_query(instance, path), &headers, None)
            .await
            .map(|_| ())
    }

    /// Create a backup of one instance and return its name.
    ///
    /// `expires_at` is an RFC 3339 timestamp after which Incus deletes the
    /// backup on its own.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn create_backup(
        &self,
        name: &str,
        backup: &str,
        expires_at: Option<&str>,
    ) -> Result<(), IncusError> {
        let mut body = serde_json::json!({
            "name": backup,
            "instance_only": true,
            "optimized_storage": false,
        });
        if let Some(expires_at) = expires_at {
            body["expires_at"] = serde_json::Value::String(expires_at.to_owned());
        }
        self.request("POST", &format!("/instances/{name}/backups"), Some(body))
            .await
            .map(|_| ())
    }

    /// Download one instance backup archive.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn export_backup_file(
        &self,
        name: &str,
        backup: &str,
    ) -> Result<Vec<u8>, IncusError> {
        self.transport
            .file_request(
                "GET",
                &format!("/instances/{name}/backups/{backup}/export"),
                &[],
                None,
            )
            .await
            .map(|response| response.body)
    }

    /// Delete one instance backup.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn delete_backup(&self, name: &str, backup: &str) -> Result<(), IncusError> {
        self.request(
            "DELETE",
            &format!("/instances/{name}/backups/{backup}"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Restore one instance from one of its backups.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn restore_backup(&self, name: &str, backup: &str) -> Result<(), IncusError> {
        self.request(
            "POST",
            &format!("/instances/{name}/backups/{backup}?action=restore"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Upload a backup archive as an instance and return the operation id to wait on.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn start_import(&self, archive: &[u8]) -> Result<Option<String>, IncusError> {
        let headers = vec![(
            "Content-Type".to_owned(),
            "application/octet-stream".to_owned(),
        )];
        let response = self
            .transport
            .file_request("POST", "/instances", &headers, Some(archive.to_vec()))
            .await?;
        let value = serde_json::from_slice::<serde_json::Value>(&response.body).ok();
        Ok(value.and_then(|value| {
            value
                .get("operation")
                .and_then(serde_json::Value::as_str)
                .filter(|url| !url.is_empty())
                .map(|url| url.rsplit('/').next().unwrap_or_default().to_owned())
        }))
    }

    /// Wait for one Incus operation to finish.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when the operation fails or cannot be read.
    pub async fn wait(&self, operation: &str) -> Result<(), IncusError> {
        self.transport.wait(operation).await
    }

    /// Ask Incus to cancel one operation.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError`] when Incus refuses or cannot be reached.
    pub async fn cancel_operation(&self, operation: &str) -> Result<(), IncusError> {
        self.request("DELETE", &format!("/operations/{operation}"), None)
            .await
            .map(|_| ())
    }
}

/// The status word Incus reports, as the API's own enum.
pub(crate) fn status_of(word: &str) -> IncusStatus {
    match word {
        "Running" => IncusStatus::Running,
        "Starting" => IncusStatus::Starting,
        "Stopping" => IncusStatus::Stopping,
        "Stopped" | "Frozen" | "Freezing" => IncusStatus::Stopped,
        "Error" => IncusStatus::Error,
        "Deleting" => IncusStatus::Deleting,
        _ => IncusStatus::Creating,
    }
}

/// The first global IPv4 address on a non-loopback interface.
fn guest_ip(metadata: &Value) -> Option<String> {
    let network = metadata.get("network")?.as_object()?;
    for (name, interface) in network {
        if name == "lo" {
            continue;
        }
        let Some(addresses) = interface.get("addresses").and_then(Value::as_array) else {
            continue;
        };
        for address in addresses {
            let family = address.get("family").and_then(Value::as_str);
            let scope = address.get("scope").and_then(Value::as_str);
            let value = address.get("address").and_then(Value::as_str);
            if family == Some("inet")
                && scope == Some("global")
                && value.is_some_and(|value| value != "127.0.0.1")
            {
                return value.map(str::to_owned);
            }
        }
    }
    None
}

/// Parse an Incus size string such as `1024MiB` or `1GiB` into megabytes.
pub(crate) fn parse_size_mb(text: &str) -> u64 {
    let text = text.trim();
    if text.is_empty() {
        return 0;
    }
    let split = text
        .find(|character: char| !(character.is_ascii_digit() || character == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let multiplier: u128 = match unit.trim() {
        "" | "B" => 1,
        "kB" => 1_000,
        "KB" | "KiB" => 1024,
        "MB" => 1_000_000,
        "MiB" => 1024 * 1024,
        "GB" => 1_000_000_000,
        "GiB" => 1024 * 1024 * 1024,
        "TB" => 1_000_000_000_000,
        "TiB" => 1024 * 1024 * 1024 * 1024,
        _ => return 0,
    };
    let mut parts = number.splitn(2, '.');
    let whole: u128 = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let fraction = parts.next().unwrap_or("");
    let scale = 10_u128
        .checked_pow(u32::try_from(fraction.len()).unwrap_or(0))
        .unwrap_or(1);
    let fraction_value: u128 = fraction.parse().unwrap_or(0);
    let total = whole.saturating_mul(scale).saturating_add(fraction_value);
    let bytes = total.saturating_mul(multiplier) / scale;
    let mebibyte = 1024 * 1024;
    if bytes < mebibyte {
        return 0;
    }
    u64::try_from((bytes + mebibyte / 2) / mebibyte).unwrap_or(u64::MAX)
}

/// Read the file metadata from the headers the file API returns.
fn file_meta_from_headers(headers: &BTreeMap<String, String>) -> IncusFileMeta {
    let kind = match headers.get("x-incus-type").map(String::as_str) {
        Some("directory") => IncusFileKind::Directory,
        Some("symlink") => IncusFileKind::Symlink,
        _ => IncusFileKind::File,
    };
    let mode = headers.get("x-incus-mode").cloned().unwrap_or_default();
    let size_bytes = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let modified_at_unix_ms = headers
        .get("x-incus-modified")
        .map_or(0, |text| parse_incus_modified(text));

    IncusFileMeta {
        kind,
        mode,
        size_bytes,
        modified_at_unix_ms,
    }
}

/// Parse the modification time Incus writes in `X-Incus-modified`.
///
/// Incus formats it as Go's `time.Time.String()` in UTC, for example
/// `2026-12-17 21:00:00.123456789 +0000 UTC`. Only the date and time are
/// needed; the zone is always UTC.
fn parse_incus_modified(text: &str) -> i64 {
    if text.len() < 19 {
        return 0;
    }
    let field = |range: std::ops::Range<usize>| -> Option<i64> {
        text.get(range).and_then(|part| part.parse().ok())
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        field(0..4),
        field(5..7),
        field(8..10),
        field(11..13),
        field(14..16),
        field(17..19),
    ) else {
        return 0;
    };
    let days = days_from_civil(year, month, day);
    (days * 86_400 + hour * 3_600 + minute * 60 + second) * 1000
}

/// Days since the Unix epoch for a civil date, after Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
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
                memory_limit_mb: 512,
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
            network: None,
            pool: "leaf".to_owned(),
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
            network: None,
            pool: "leaf".to_owned(),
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

    #[test]
    fn an_images_alias_becomes_a_simplestreams_source() {
        let source = image_source("images:debian/12");

        assert_eq!(source["type"], "image");
        assert_eq!(source["alias"], "debian/12");
        assert_eq!(source["protocol"], "simplestreams");
        assert_eq!(source["server"], crate::catalog::IMAGES_SERVER);
    }

    #[test]
    fn incus_memory_limits_parse_to_megabytes() {
        assert_eq!(parse_size_mb("1024MiB"), 1024);
        assert_eq!(parse_size_mb("2GiB"), 2048);
        assert_eq!(parse_size_mb("512MB"), 488);
        assert_eq!(parse_size_mb("50%"), 0);
        assert_eq!(parse_size_mb(""), 0);
    }
}
