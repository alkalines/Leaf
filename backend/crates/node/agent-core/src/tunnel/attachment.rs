//! The local attachment port a tunnel stream relays between the panel and the
//! node's provider.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::Stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use super::{TunnelKind, TunnelLimits, TunnelRequest};

/// One local attachment opened for a tunnel stream.
///
/// The manager takes the output stream and the input sender once, when the
/// stream opens, and calls [`close`](Self::close) when the stream ends for any
/// reason so the provider releases its local resources.
#[async_trait]
pub trait TunnelStream: Send {
    /// The chunks the local provider produces for the panel. The manager
    /// splits them to the frame bound and applies backpressure through its
    /// bounded outbound channel.
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>>;

    /// The bounded channel the manager writes panel chunks into. A full
    /// channel means the local consumer is slow and cancels the stream.
    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>>;

    /// Stop the attachment and release its local resources.
    async fn close(&mut self);
}

/// Opens the local attachment for one tunnel stream.
#[async_trait]
pub trait TunnelAttachment: Send + Sync {
    /// Attach the local provider for `request` within `limits`.
    ///
    /// `action` is the capability action the manager verified for the stream,
    /// such as `file.download` or `tunnel.console`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] or another provider failure when
    /// the attachment cannot be opened; the manager reports it as
    /// `AttachmentUnavailable`.
    async fn open(
        &self,
        request: &TunnelRequest,
        action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError>;
}

/// The default attachment for kinds with no local provider yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableAttachment;

#[async_trait]
impl TunnelAttachment for UnavailableAttachment {
    async fn open(
        &self,
        _request: &TunnelRequest,
        _action: &str,
        _limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError> {
        Err(DomainError::unsupported("tunnel attachment"))
    }
}

static UNAVAILABLE: UnavailableAttachment = UnavailableAttachment;

/// The local attachments registered per stream kind.
///
/// Kinds without a registered attachment fall back to
/// [`UnavailableAttachment`], so the manager never invents a local provider.
#[derive(Default)]
pub struct TunnelAttachments {
    entries: HashMap<TunnelKind, Arc<dyn TunnelAttachment>>,
}

impl TunnelAttachments {
    /// An empty registry: every kind reports its attachment unavailable.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `attachment` for `kind`.
    #[must_use]
    pub fn with(mut self, kind: TunnelKind, attachment: Arc<dyn TunnelAttachment>) -> Self {
        self.register(kind, attachment);
        self
    }

    /// Register `attachment` for `kind`.
    pub fn register(&mut self, kind: TunnelKind, attachment: Arc<dyn TunnelAttachment>) {
        self.entries.insert(kind, attachment);
    }

    /// Return a registry with `attachment` registered for `kind`, keeping the
    /// existing entries.
    #[must_use]
    pub fn with_entry(&self, kind: TunnelKind, attachment: Arc<dyn TunnelAttachment>) -> Self {
        let mut entries = self.entries.clone();
        entries.insert(kind, attachment);
        Self { entries }
    }

    /// The attachment for `kind`, or the unavailable fallback.
    #[must_use]
    pub fn attachment(&self, kind: TunnelKind) -> &dyn TunnelAttachment {
        match self.entries.get(&kind) {
            Some(attachment) => attachment.as_ref(),
            None => &UNAVAILABLE,
        }
    }
}
