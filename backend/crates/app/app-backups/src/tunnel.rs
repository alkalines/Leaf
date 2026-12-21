//! Streamed backup archive transfers through the panel tunnel.
//!
//! The panel opens a `Backup` tunnel stream with a short-lived panel-signed
//! grant bound to one node, instance, archive resource, and size. The node
//! verifies the grant with public material only and streams the archive in
//! bounded binary frames. This module owns the port the backup service calls
//! and the adapter over the shared node tunnel transport; tests use a fake.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use app_tunnel::{TunnelFrame, TunnelKind, TunnelStream, TunnelTransport, TunnelTransportRequest};
use async_trait::async_trait;
use domain_backups::BackupId;
use domain_nodes::gateway::InstanceRef;
use domain_nodes::{BackupStore, NodeGrantIssuer, NodeGrantSigner, NodePqPublicKey};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::NodeId;
use serde::Serialize;

/// Largest archive chunk the panel puts in one backup tunnel frame.
pub const BACKUP_FRAME_BYTES: usize = 64 * 1024;
/// The grant action a streamed backup download requires.
pub const BACKUP_DOWNLOAD_ACTION: &str = "backup.download";
/// The grant action a streamed backup upload requires.
pub const BACKUP_UPLOAD_ACTION: &str = "backup.upload";

/// Everything the panel needs to open one streamed backup transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupTunnelRequest {
    node_id: NodeId,
    instance: InstanceRef,
    backup_id: BackupId,
    store: BackupStore,
    checksum: Option<String>,
    size: Option<u64>,
}

impl BackupTunnelRequest {
    /// Build a transfer request for one backup archive.
    #[must_use]
    pub fn new(
        node_id: NodeId,
        instance: InstanceRef,
        backup_id: BackupId,
        store: BackupStore,
        checksum: Option<String>,
        size: Option<u64>,
    ) -> Self {
        Self {
            node_id,
            instance,
            backup_id,
            store,
            checksum,
            size,
        }
    }

    /// The node that owns the archive.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The instance the archive belongs to.
    #[must_use]
    pub fn instance(&self) -> &InstanceRef {
        &self.instance
    }

    /// The panel's backup identifier.
    #[must_use]
    pub fn backup_id(&self) -> BackupId {
        self.backup_id
    }

    /// The node-safe store descriptor: no long-lived credentials.
    #[must_use]
    pub fn store(&self) -> &BackupStore {
        &self.store
    }

    /// The expected SHA-256 checksum in lowercase hex, when known.
    #[must_use]
    pub fn checksum(&self) -> Option<&str> {
        self.checksum.as_deref()
    }

    /// The archive size in bytes, when known.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }
}

/// One live streamed backup transfer.
#[async_trait]
pub trait BackupTunnelStream: Send {
    /// The next archive chunk, or `None` once the node ended the stream.
    ///
    /// # Errors
    ///
    /// Returns the transport failure when the stream cannot be read.
    async fn recv_chunk(&mut self) -> Result<Option<Vec<u8>>, DomainError>;

    /// Send one bounded archive chunk to the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an oversized chunk and the
    /// transport failure when the frame cannot be sent.
    async fn send_chunk(&mut self, chunk: Vec<u8>) -> Result<(), DomainError>;

    /// Send the end-of-input marker so the node finishes and commits.
    ///
    /// # Errors
    ///
    /// Returns the transport failure when the marker cannot be sent.
    async fn finish_input(&mut self) -> Result<(), DomainError>;

    /// Cancel the transfer so the node stops reading or writing.
    fn cancel(&self);
}

/// Opens streamed backup transfers over the node tunnel.
#[async_trait]
pub trait BackupTunnel: Send + Sync {
    /// Open a streamed download of a backup archive.
    ///
    /// # Errors
    ///
    /// Returns the grant, node-key, or transport failure when the stream
    /// cannot open.
    async fn open_download(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError>;

    /// Open a streamed upload of a backup archive.
    ///
    /// # Errors
    ///
    /// Returns the grant, node-key, or transport failure when the stream
    /// cannot open.
    async fn open_upload(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError>;
}

/// Resolves a node's verified static post-quantum public key.
#[async_trait]
pub trait BackupNodeKeys: Send + Sync {
    /// The node's verified public key.
    ///
    /// # Errors
    ///
    /// Returns the node lookup or verification failure.
    async fn public_key(&self, node: NodeId) -> Result<NodePqPublicKey, DomainError>;
}

/// The resource JSON the panel binds into a backup tunnel grant.
#[derive(Serialize)]
struct BackupTunnelResource<'a> {
    backup_id: &'a str,
    checksum: Option<&'a str>,
    schema: &'a str,
    configuration: &'a BTreeMap<String, String>,
    location: &'a str,
}

/// Opens backup tunnel streams over the shared node tunnel transport.
pub struct NodeBackupTunnel {
    transport: Arc<dyn TunnelTransport>,
    issuer: NodeGrantIssuer,
    keys: Arc<dyn BackupNodeKeys>,
    next_stream_id: AtomicU64,
}

impl std::fmt::Debug for NodeBackupTunnel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NodeBackupTunnel")
            .finish_non_exhaustive()
    }
}

impl NodeBackupTunnel {
    /// Build the tunnel adapter over the node transport, grant signer, and key
    /// source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the grant lifetime is not
    /// positive.
    pub fn new(
        transport: Arc<dyn TunnelTransport>,
        signer: Arc<dyn NodeGrantSigner>,
        keys: Arc<dyn BackupNodeKeys>,
        clock: Arc<dyn Clock>,
        ttl_seconds: i64,
    ) -> Result<Self, DomainError> {
        let issuer = NodeGrantIssuer::new(signer, clock, ttl_seconds)?;
        Ok(Self {
            transport,
            issuer,
            keys,
            next_stream_id: AtomicU64::new(1),
        })
    }

    async fn open(
        &self,
        request: BackupTunnelRequest,
        action: &str,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError> {
        if request.store.location.trim().is_empty() {
            return Err(DomainError::validation("location", "must not be blank"));
        }
        let resource = BackupTunnelResource {
            backup_id: &request.backup_id.to_string(),
            checksum: request.checksum.as_deref(),
            schema: &request.store.schema,
            configuration: &request.store.configuration,
            location: &request.store.location,
        };
        let resource = serde_json::to_string(&resource)
            .map_err(|error| DomainError::validation("resource", error.to_string()))?;
        let instance = GrantInstance::new(request.instance.kind().as_str(), request.instance.id())?;
        let minted = self
            .issuer
            .issue(
                &request.node_id,
                action,
                Some(instance),
                Some(&resource),
                request.size,
                true,
            )
            .await?;
        let public_key = self.keys.public_key(request.node_id).await?;
        let stream_id = self.allocate_stream_id();
        let transport_request = TunnelTransportRequest::new(
            request.node_id,
            public_key,
            stream_id,
            TunnelKind::Backup,
            minted.token,
            GrantInstance::new(request.instance.kind().as_str(), request.instance.id())?,
            Some(resource),
            request.size,
        );
        let stream = self.transport.open(transport_request).await?;
        Ok(Box::new(NodeBackupTunnelStream::new(stream)))
    }

    fn allocate_stream_id(&self) -> u32 {
        loop {
            let id = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
            if let Ok(id) = u32::try_from(id)
                && id != 0
            {
                return id;
            }
        }
    }
}

#[async_trait]
impl BackupTunnel for NodeBackupTunnel {
    async fn open_download(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError> {
        self.open(request, BACKUP_DOWNLOAD_ACTION).await
    }

    async fn open_upload(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError> {
        self.open(request, BACKUP_UPLOAD_ACTION).await
    }
}

struct NodeBackupTunnelStream {
    stream: Arc<dyn TunnelStream>,
    next_sequence: AtomicU64,
    closed: std::sync::atomic::AtomicBool,
}

impl NodeBackupTunnelStream {
    fn new(stream: Arc<dyn TunnelStream>) -> Self {
        Self {
            stream,
            next_sequence: AtomicU64::new(0),
            closed: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Drop for NodeBackupTunnelStream {
    fn drop(&mut self) {
        if !self.closed.load(Ordering::SeqCst) {
            self.stream.cancel();
        }
    }
}

#[async_trait]
impl BackupTunnelStream for NodeBackupTunnelStream {
    async fn recv_chunk(&mut self) -> Result<Option<Vec<u8>>, DomainError> {
        loop {
            let Some(frame) = self.stream.recv().await? else {
                return Ok(None);
            };
            if frame.end() {
                return Ok(None);
            }
            if !frame.data().is_empty() {
                return Ok(Some(frame.data().to_vec()));
            }
        }
    }

    async fn send_chunk(&mut self, chunk: Vec<u8>) -> Result<(), DomainError> {
        if chunk.len() > BACKUP_FRAME_BYTES {
            return Err(DomainError::validation(
                "frame",
                format!(
                    "{} bytes exceeds the {BACKUP_FRAME_BYTES}-byte frame bound",
                    chunk.len()
                ),
            ));
        }
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.stream
            .send_frame(TunnelFrame::new(sequence, chunk, false))
            .await
    }

    async fn finish_input(&mut self) -> Result<(), DomainError> {
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.stream
            .send_frame(TunnelFrame::new(sequence, Vec::new(), true))
            .await
    }

    fn cancel(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.stream.cancel();
    }
}
