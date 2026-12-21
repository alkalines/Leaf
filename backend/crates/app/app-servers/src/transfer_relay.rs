//! Panel-mediated transfer byte path: scoped grants and bounded relay chunks.
//!
//! Transfer bytes never travel directly between nodes. The panel mints a
//! single-use asymmetric export grant for the source node and an import grant
//! for the destination node, opens one `Transfer` tunnel stream on each node,
//! and relays bounded chunks through the panel. The object-store path instead
//! issues one scoped, expiring object grant per node and hands the copy to an
//! object-store adapter. A direct node-to-node target is always refused.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use app_tunnel::{
    TunnelFrame, TunnelKind as AppTunnelKind, TunnelStream, TunnelTransport, TunnelTransportRequest,
};
use async_trait::async_trait;
use domain_nodes::NodePqPublicKey;
use domain_nodes::gateway::InstanceRef;
use domain_nodes::grants::{
    MintedGrant, NodeGrantIssuer, NodeGrantSigner, ObjectStoreGrantAction, TransferGrantAction,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{NodeId, ServerId, TransferId};
use tokio::sync::Notify;

use crate::tunnel::NodePqKeySource;

/// Largest payload the panel puts in one transfer relay frame.
pub const TRANSFER_FRAME_BYTES: usize = 64 * 1024;

/// Default cap for one relayed or object-stored transfer archive, in bytes.
pub const DEFAULT_TRANSFER_LIMIT_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// How transfer bytes reach the destination node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferBytePath {
    /// The panel relays bounded chunks between each node and the panel.
    PanelRelay,
    /// Each node receives a scoped, expiring object-store grant for its part.
    ObjectStore,
    /// A direct node-to-node connection, which the panel never permits.
    Direct {
        /// The node the caller wanted to reach directly.
        target_node: NodeId,
    },
}

/// A cancellation flag shared with one in-flight transfer relay.
#[derive(Debug, Clone, Default)]
pub struct TransferCancel {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl TransferCancel {
    /// Build an uncancelled flag.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancel the relay; a relay waiting on a frame or the flag stops.
    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    /// Whether the transfer was cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Resolve once the flag is cancelled, without losing a wakeup.
    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
            if self.is_cancelled() {
                return;
            }
        }
    }
}

/// One progress update the relay reports as chunks move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferProgress {
    bytes: u64,
    message: String,
}

impl TransferProgress {
    /// Bytes relayed so far.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// What the relay is doing.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Where the panel relay reports chunk progress.
#[async_trait]
pub trait TransferProgressSink: Send {
    /// Report one progress update.
    async fn progress(&mut self, progress: TransferProgress);
}

/// A progress sink that discards updates.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopTransferProgress;

#[async_trait]
impl TransferProgressSink for NoopTransferProgress {
    async fn progress(&mut self, _progress: TransferProgress) {}
}

/// What the panel relay needs to move one instance archive between two nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRelayRequest {
    transfer_id: TransferId,
    server_id: ServerId,
    instance: InstanceRef,
    source_node: NodeId,
    target_node: NodeId,
    allocations: Vec<String>,
    path: TransferBytePath,
}

impl TransferRelayRequest {
    /// Build a relay request, refusing a transfer to the same node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when source and target are the
    /// same node.
    pub fn new(
        transfer_id: TransferId,
        server_id: ServerId,
        instance: InstanceRef,
        source_node: NodeId,
        target_node: NodeId,
        allocations: Vec<String>,
        path: TransferBytePath,
    ) -> Result<Self, DomainError> {
        if source_node == target_node {
            return Err(DomainError::validation(
                "target_node",
                "source and target must differ",
            ));
        }
        Ok(Self {
            transfer_id,
            server_id,
            instance,
            source_node,
            target_node,
            allocations,
            path,
        })
    }

    /// The transfer the bytes belong to.
    #[must_use]
    pub fn transfer_id(&self) -> TransferId {
        self.transfer_id
    }

    /// The server being moved.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The instance being moved.
    #[must_use]
    pub fn instance(&self) -> &InstanceRef {
        &self.instance
    }

    /// The node the instance leaves.
    #[must_use]
    pub fn source_node(&self) -> NodeId {
        self.source_node
    }

    /// The node the instance moves to.
    #[must_use]
    pub fn target_node(&self) -> NodeId {
        self.target_node
    }

    /// The allocations reserved on the target node.
    #[must_use]
    pub fn allocations(&self) -> &[String] {
        &self.allocations
    }

    /// How the bytes travel.
    #[must_use]
    pub fn path(&self) -> &TransferBytePath {
        &self.path
    }
}

/// Relays transfer bytes between two nodes through the panel or an object
/// store.
#[async_trait]
pub trait TransferRelay: Send + Sync {
    /// Move the archive for `request`, reporting progress and honouring
    /// `cancel`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a direct node-to-node target,
    /// [`DomainError::Conflict`] when cancelled, and the grant, node, or
    /// transport failure.
    async fn relay(
        &self,
        request: TransferRelayRequest,
        cancel: TransferCancel,
        progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError>;
}

/// A relay that accepts every request without moving bytes, for composition
/// roots and tests that drive callbacks directly.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopTransferRelay;

#[async_trait]
impl TransferRelay for NoopTransferRelay {
    async fn relay(
        &self,
        _request: TransferRelayRequest,
        _cancel: TransferCancel,
        _progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError> {
        Ok(())
    }
}

/// One object-store transfer handed to the object-store adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectStoreTransfer {
    object_key: String,
    source_node: NodeId,
    target_node: NodeId,
    source_grant: MintedGrant,
    target_grant: MintedGrant,
    instance: GrantInstance,
    allocations: Vec<String>,
}

impl ObjectStoreTransfer {
    /// Build an object-store transfer from the chosen key and scoped grants.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key is blank or the nodes
    /// are the same.
    pub fn new(
        object_key: impl Into<String>,
        source_node: NodeId,
        target_node: NodeId,
        source_grant: MintedGrant,
        target_grant: MintedGrant,
        instance: GrantInstance,
        allocations: Vec<String>,
    ) -> Result<Self, DomainError> {
        let object_key = object_key.into();
        if object_key.trim().is_empty() {
            return Err(DomainError::validation("object_key", "must not be blank"));
        }
        if source_node == target_node {
            return Err(DomainError::validation(
                "target_node",
                "source and target must differ",
            ));
        }
        Ok(Self {
            object_key,
            source_node,
            target_node,
            source_grant,
            target_grant,
            instance,
            allocations,
        })
    }

    /// The object key both grants are scoped to.
    #[must_use]
    pub fn object_key(&self) -> &str {
        &self.object_key
    }

    /// The node that uploads the object.
    #[must_use]
    pub fn source_node(&self) -> NodeId {
        self.source_node
    }

    /// The node that downloads the object.
    #[must_use]
    pub fn target_node(&self) -> NodeId {
        self.target_node
    }

    /// The scoped put grant for the source node.
    #[must_use]
    pub fn source_grant(&self) -> &MintedGrant {
        &self.source_grant
    }

    /// The scoped get grant for the target node.
    #[must_use]
    pub fn target_grant(&self) -> &MintedGrant {
        &self.target_grant
    }

    /// The instance the transfer moves.
    #[must_use]
    pub fn instance(&self) -> &GrantInstance {
        &self.instance
    }

    /// The allocations reserved on the target node.
    #[must_use]
    pub fn allocations(&self) -> &[String] {
        &self.allocations
    }
}

/// Copies one object between nodes using the panel-issued scoped grants.
#[async_trait]
pub trait TransferObjectStore: Send + Sync {
    /// Copy the archive object named by `transfer`.
    ///
    /// # Errors
    ///
    /// Returns the object store's failure.
    async fn transfer(&self, transfer: ObjectStoreTransfer) -> Result<(), DomainError>;
}

/// Opens the authenticated node event channel a transfer's callbacks travel
/// over before the relay starts moving bytes.
#[async_trait]
pub trait TransferEventChannel: Send + Sync {
    /// Ensure the event channel to `node` is open.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node cannot be reached
    /// or the subscription cannot be sent.
    async fn ensure(&self, node: NodeId, key: &NodePqPublicKey) -> Result<(), DomainError>;
}

/// The panel's transfer relay over node tunnels and optional object storage.
pub struct PanelTransferRelay {
    transport: Arc<dyn TunnelTransport>,
    issuer: NodeGrantIssuer,
    keys: Arc<dyn NodePqKeySource>,
    object_store: Option<Arc<dyn TransferObjectStore>>,
    event_channel: Option<Arc<dyn TransferEventChannel>>,
    max_transfer_bytes: u64,
    next_stream_id: AtomicU32,
}

impl std::fmt::Debug for PanelTransferRelay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PanelTransferRelay")
            .field("max_transfer_bytes", &self.max_transfer_bytes)
            .field("object_store", &self.object_store.is_some())
            .finish_non_exhaustive()
    }
}

impl PanelTransferRelay {
    /// Build the relay over the panel tunnel transport, grant signer, and node
    /// key source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the grant lifetime is not
    /// positive.
    pub fn new(
        transport: Arc<dyn TunnelTransport>,
        signer: Arc<dyn NodeGrantSigner>,
        keys: Arc<dyn NodePqKeySource>,
        clock: Arc<dyn Clock>,
        ttl_seconds: i64,
    ) -> Result<Self, DomainError> {
        let issuer = NodeGrantIssuer::new(signer, clock, ttl_seconds)?;
        Ok(Self {
            transport,
            issuer,
            keys,
            object_store: None,
            event_channel: None,
            max_transfer_bytes: DEFAULT_TRANSFER_LIMIT_BYTES,
            next_stream_id: AtomicU32::new(1),
        })
    }

    /// Open the node event channel through `channel` before relaying bytes.
    #[must_use]
    pub fn with_event_channel(mut self, channel: Arc<dyn TransferEventChannel>) -> Self {
        self.event_channel = Some(channel);
        self
    }

    /// Use `store` for the object-store byte path.
    #[must_use]
    pub fn with_object_store(mut self, store: Arc<dyn TransferObjectStore>) -> Self {
        self.object_store = Some(store);
        self
    }

    /// Cap object-store grants at `bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `bytes` is zero.
    pub fn with_max_transfer_bytes(mut self, bytes: u64) -> Result<Self, DomainError> {
        if bytes == 0 {
            return Err(DomainError::validation(
                "max_transfer_bytes",
                "must be positive",
            ));
        }
        self.max_transfer_bytes = bytes;
        Ok(self)
    }

    fn allocate_stream_id(&self) -> u32 {
        loop {
            let id = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                return id;
            }
        }
    }

    async fn relay_object_store(
        &self,
        request: &TransferRelayRequest,
        mut progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError> {
        let store = self
            .object_store
            .as_ref()
            .ok_or_else(|| DomainError::unsupported("object-store transfer"))?;
        let instance = grant_instance(request.instance())?;
        let transfer_id = request.transfer_id().to_string();
        let object_key = format!("transfers/{transfer_id}/{}", request.server_id());
        let source_grant = self
            .issuer
            .issue_object_store(
                &request.source_node(),
                ObjectStoreGrantAction::Put,
                instance.clone(),
                &object_key,
                self.max_transfer_bytes,
            )
            .await?;
        let target_grant = self
            .issuer
            .issue_object_store(
                &request.target_node(),
                ObjectStoreGrantAction::Get,
                instance.clone(),
                &object_key,
                self.max_transfer_bytes,
            )
            .await?;
        let transfer = ObjectStoreTransfer::new(
            object_key,
            request.source_node(),
            request.target_node(),
            source_grant,
            target_grant,
            instance,
            request.allocations().to_vec(),
        )?;
        store.transfer(transfer).await?;
        progress
            .progress(TransferProgress {
                bytes: 0,
                message: "the transfer archive is stored".to_owned(),
            })
            .await;
        Ok(())
    }

    async fn relay_panel(
        &self,
        request: &TransferRelayRequest,
        cancel: TransferCancel,
        mut progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError> {
        let source_key = self.keys.public_key(request.source_node()).await?;
        let target_key = self.keys.public_key(request.target_node()).await?;
        if let Some(channel) = &self.event_channel {
            channel.ensure(request.source_node(), &source_key).await?;
            channel.ensure(request.target_node(), &target_key).await?;
        }
        let instance = grant_instance(request.instance())?;
        let transfer_id = request.transfer_id().to_string();
        let export_grant = self
            .issuer
            .issue_transfer(
                &request.source_node(),
                TransferGrantAction::Export,
                instance.clone(),
                &transfer_id,
            )
            .await?;
        let export = self
            .transport
            .open(TunnelTransportRequest::new(
                request.source_node(),
                source_key,
                self.allocate_stream_id(),
                AppTunnelKind::Transfer,
                export_grant.token,
                instance.clone(),
                Some(transfer_id.clone()),
                None,
            ))
            .await?;

        let import = match self
            .open_import(request, instance, &transfer_id, target_key)
            .await
        {
            Ok(stream) => stream,
            Err(error) => {
                export.cancel();
                return Err(error);
            }
        };

        match relay_chunks(export.as_ref(), import.as_ref(), &cancel, progress.as_mut()).await {
            Ok(total) => {
                let _ = export.close().await;
                let _ = import.close().await;
                progress
                    .progress(TransferProgress {
                        bytes: total,
                        message: "the transfer archive is relayed".to_owned(),
                    })
                    .await;
                Ok(())
            }
            Err(error) => {
                export.cancel();
                import.cancel();
                let _ = export.close().await;
                let _ = import.close().await;
                Err(error)
            }
        }
    }

    async fn open_import(
        &self,
        request: &TransferRelayRequest,
        instance: GrantInstance,
        transfer_id: &str,
        target_key: NodePqPublicKey,
    ) -> Result<Arc<dyn TunnelStream>, DomainError> {
        let import_grant = self
            .issuer
            .issue_transfer(
                &request.target_node(),
                TransferGrantAction::Import,
                instance.clone(),
                transfer_id,
            )
            .await?;
        self.transport
            .open(TunnelTransportRequest::new(
                request.target_node(),
                target_key,
                self.allocate_stream_id(),
                AppTunnelKind::Transfer,
                import_grant.token,
                instance,
                Some(transfer_id.to_owned()),
                None,
            ))
            .await
    }
}

#[async_trait]
impl TransferRelay for PanelTransferRelay {
    async fn relay(
        &self,
        request: TransferRelayRequest,
        cancel: TransferCancel,
        progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError> {
        match request.path().clone() {
            TransferBytePath::Direct { .. } => Err(DomainError::Forbidden),
            TransferBytePath::ObjectStore => self.relay_object_store(&request, progress).await,
            TransferBytePath::PanelRelay => self.relay_panel(&request, cancel, progress).await,
        }
    }
}

async fn relay_chunks(
    export: &dyn TunnelStream,
    import: &dyn TunnelStream,
    cancel: &TransferCancel,
    progress: &mut dyn TransferProgressSink,
) -> Result<u64, DomainError> {
    let mut sequence = 0u64;
    let mut total = 0u64;
    loop {
        let frame = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                return Err(DomainError::conflict("the transfer was cancelled"));
            }
            frame = export.recv() => frame?,
        };
        let Some(frame) = frame else {
            send_end(import, &mut sequence).await?;
            return Ok(total);
        };
        let data = frame.data();
        if data.is_empty() && !frame.end() {
            continue;
        }
        for part in data.chunks(TRANSFER_FRAME_BYTES) {
            import
                .send_frame(TunnelFrame::new(sequence, part.to_vec(), false))
                .await?;
            sequence += 1;
            total = total.saturating_add(u64::try_from(part.len()).unwrap_or(u64::MAX));
            progress
                .progress(TransferProgress {
                    bytes: total,
                    message: "relaying transfer bytes".to_owned(),
                })
                .await;
        }
        if frame.end() {
            send_end(import, &mut sequence).await?;
            return Ok(total);
        }
    }
}

async fn send_end(import: &dyn TunnelStream, sequence: &mut u64) -> Result<(), DomainError> {
    import
        .send_frame(TunnelFrame::new(*sequence, Vec::new(), true))
        .await?;
    *sequence += 1;
    Ok(())
}

fn grant_instance(instance: &InstanceRef) -> Result<GrantInstance, DomainError> {
    GrantInstance::new(instance.kind().as_str(), instance.id()).map_err(DomainError::from)
}
