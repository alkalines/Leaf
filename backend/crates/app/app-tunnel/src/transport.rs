//! The panel's port to a node tunnel and the frames it carries.
//!
//! The agent-client adapter implements [`TunnelTransport`] over the shared node
//! connection; tests implement it with a fake. The panel session manager never
//! depends on the transport implementation.

use std::sync::Arc;

use async_trait::async_trait;
use domain_nodes::NodePqPublicKey;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::NodeId;

use crate::kind::TunnelKind;
use crate::session::TunnelCloseReason;

/// One bounded frame on a tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelFrame {
    sequence: u64,
    data: Vec<u8>,
    end: bool,
}

impl TunnelFrame {
    /// Build a frame with its sequence number and end-of-stream marker.
    #[must_use]
    pub fn new(sequence: u64, data: Vec<u8>, end: bool) -> Self {
        Self {
            sequence,
            data,
            end,
        }
    }

    /// The frame's sequence number.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// The frame payload bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Whether this frame ends the stream.
    #[must_use]
    pub fn end(&self) -> bool {
        self.end
    }
}

/// Everything the node needs to open one scoped tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelTransportRequest {
    node_id: NodeId,
    public_key: NodePqPublicKey,
    stream_id: u32,
    kind: TunnelKind,
    capability_token: String,
    instance: GrantInstance,
    resource: Option<String>,
    size: Option<u64>,
}

impl TunnelTransportRequest {
    /// Build the request the session manager hands to the node transport.
    ///
    /// The session manager normally constructs this; adapters and contract
    /// tests build one directly.
    #[expect(
        clippy::too_many_arguments,
        reason = "the request mirrors every binding the node verifies"
    )]
    #[must_use]
    pub fn new(
        node_id: NodeId,
        public_key: NodePqPublicKey,
        stream_id: u32,
        kind: TunnelKind,
        capability_token: String,
        instance: GrantInstance,
        resource: Option<String>,
        size: Option<u64>,
    ) -> Self {
        Self {
            node_id,
            public_key,
            stream_id,
            kind,
            capability_token,
            instance,
            resource,
            size,
        }
    }

    /// The node that hosts the stream.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The node's verified static post-quantum public key.
    #[must_use]
    pub fn public_key(&self) -> &NodePqPublicKey {
        &self.public_key
    }

    /// The panel-chosen stream identifier, non-zero.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The stream kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The panel-signed capability token handed to the node.
    #[must_use]
    pub fn capability_token(&self) -> &str {
        &self.capability_token
    }

    /// The instance binding the capability must match.
    #[must_use]
    pub fn instance(&self) -> &GrantInstance {
        &self.instance
    }

    /// The path or object binding, when any.
    #[must_use]
    pub fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }

    /// The size cap in bytes, when any.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }
}

/// Opens one scoped stream on a node over the shared node connection.
#[async_trait]
pub trait TunnelTransport: Send + Sync {
    /// Ask the node to open `request` and return the live stream handle.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the node refuses the capability,
    /// [`DomainError::TooManyRequests`] when the node's stream limit is
    /// reached, and [`DomainError::Unavailable`] when the node or its
    /// connection cannot serve the stream.
    async fn open(
        &self,
        request: TunnelTransportRequest,
    ) -> Result<Arc<dyn TunnelStream>, DomainError>;
}

/// One live stream on a node tunnel.
#[async_trait]
pub trait TunnelStream: Send + Sync {
    /// Send one bounded frame to the node.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure when the frame cannot be sent.
    async fn send_frame(&self, frame: TunnelFrame) -> Result<(), DomainError>;

    /// Receive the next frame from the node, or `None` when the stream ended.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure when the stream cannot be read.
    async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError>;

    /// Ask the node to close the stream and release its local attachment.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure when the close cannot be sent.
    async fn close(&self) -> Result<(), DomainError>;

    /// Synchronously mark the stream cancelled when a browser handle is
    /// dropped, so the node stops relaying without waiting for an async close.
    fn cancel(&self);

    /// Why the node closed the stream, when the transport learned a reason.
    fn close_reason(&self) -> Option<TunnelCloseReason> {
        None
    }
}
