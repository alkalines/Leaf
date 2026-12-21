//! Exporting an instance for transfer to another node and importing it on the
//! receiving node.
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use futures::Stream;
use leaf_kernel::error::DomainError;
use node_protocol::transfer::TransferCallbackPayload;
use node_protocol::tunnel::TunnelInstanceRef;
use tokio::sync::mpsc;

use crate::grants::{TRANSFER_EXPORT_ACTION, TRANSFER_IMPORT_ACTION};
use crate::kind::InstanceKind;
use crate::provider::{ExternalId, ProgressSink};
use crate::registry::ProviderRegistry;
use crate::tunnel::{TunnelAttachment, TunnelLimits, TunnelRequest, TunnelStream};

/// Where an exported instance is going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRequest {
    /// The destination node.
    pub target_node: String,
    /// Allocations reserved for the instance on the destination.
    pub allocations: Vec<String>,
}

/// Where an imported instance came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRequest {
    /// The node the instance left.
    pub source_node: String,
    /// The node the instance moves to.
    pub target_node: String,
    /// Allocations reserved for the instance on the destination.
    pub allocations: Vec<String>,
}

/// Transfer operations a provider may serve.
#[async_trait]
pub trait TransferProvider: Send + Sync {
    /// Whether this provider serves instance transfers.
    fn supports_transfers(&self) -> bool {
        false
    }

    /// Export an instance as an archive, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// transfers, or the provider's own failure.
    async fn export_instance(
        &self,
        _id: &ExternalId,
        _request: ExportRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        Err(DomainError::unsupported("transfer export"))
    }

    /// Import an exported archive as an instance, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// transfers, or the provider's own failure.
    async fn import_instance(
        &self,
        _id: &ExternalId,
        _request: ImportRequest,
        _archive: &[u8],
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("transfer import"))
    }
}

/// Publishes transfer progress and outcome callbacks over the node channel.
#[async_trait]
pub trait TransferEventSink: Send + Sync {
    /// Send one transfer callback for the panel to acknowledge and apply once.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when no node channel is attached
    /// or the channel is closed.
    async fn publish(&self, callback: TransferCallbackPayload) -> Result<(), DomainError>;
}

/// How transfer bytes reach the destination node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferRoute {
    /// Bytes travel through the panel relay: node to panel, panel to node.
    PanelRelay,
    /// A direct node-to-node connection, which never exists.
    Direct {
        /// The node the caller wanted to connect to directly.
        target_node: String,
    },
}

impl TransferRoute {
    /// Accept the panel relay and refuse a direct node-to-node target.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a direct target: nodes never
    /// connect to one another for a transfer.
    pub fn authorize(&self) -> Result<(), DomainError> {
        match self {
            Self::PanelRelay => Ok(()),
            Self::Direct { .. } => Err(DomainError::Forbidden),
        }
    }
}

impl ExportRequest {
    /// Build the export request a panel-relayed transfer uses: no direct
    /// target node and no node-to-node allocation hand-off.
    #[must_use]
    pub fn relay() -> Self {
        Self {
            target_node: String::new(),
            allocations: Vec::new(),
        }
    }
}

impl ImportRequest {
    /// Build the import request a panel-relayed transfer uses.
    #[must_use]
    pub fn relay() -> Self {
        Self {
            source_node: String::new(),
            target_node: String::new(),
            allocations: Vec::new(),
        }
    }
}

/// Opens transfer tunnel streams over the node's provider registry.
///
/// An export stream runs the provider's export and emits the archive in
/// bounded chunks; an import stream collects bounded chunks up to the stream
/// limit and imports only after the panel ends the input. Both publish
/// progress and outcome callbacks through the node channel with event ids, so
/// the panel applies each callback once.
pub struct TransferTunnelAttachment {
    registry: Arc<ProviderRegistry>,
    events: Arc<dyn TransferEventSink>,
}

impl TransferTunnelAttachment {
    /// Build the attachment over the provider registry and node event sink.
    #[must_use]
    pub fn new(registry: Arc<ProviderRegistry>, events: Arc<dyn TransferEventSink>) -> Self {
        Self { registry, events }
    }
}

#[async_trait]
impl TunnelAttachment for TransferTunnelAttachment {
    async fn open(
        &self,
        request: &TunnelRequest,
        action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError> {
        let instance = request.instance().ok_or_else(|| {
            DomainError::validation("instance", "a transfer stream needs an instance binding")
        })?;
        let kind: InstanceKind = instance.kind().parse()?;
        let id = ExternalId::new(instance.id());
        let transfer_id = request
            .resource()
            .ok_or_else(|| {
                DomainError::validation("transfer_id", "a transfer stream needs a transfer id")
            })?
            .to_owned();
        let wire_instance = TunnelInstanceRef::new(instance.kind(), instance.id())
            .map_err(|error| DomainError::validation("instance", error.to_string()))?;
        let chunk = limits.max_frame_bytes().max(1);
        match action {
            TRANSFER_EXPORT_ACTION => {
                let owner = self.registry.for_instance(&id).await?;
                if !owner.kinds().contains(&kind) {
                    return Err(DomainError::not_found("instance"));
                }
                let provider = self.registry.transfer_for_instance(&id).await?;
                Ok(Box::new(open_export(
                    provider,
                    id,
                    transfer_id,
                    wire_instance,
                    Arc::clone(&self.events),
                    chunk,
                )))
            }
            TRANSFER_IMPORT_ACTION => {
                let provider = self.registry.transfer_for_import(&id).await?;
                Ok(Box::new(open_import(
                    provider,
                    id,
                    transfer_id,
                    wire_instance,
                    Arc::clone(&self.events),
                    limits,
                )))
            }
            _ => Err(DomainError::Forbidden),
        }
    }
}

fn open_export(
    provider: Arc<dyn TransferProvider>,
    id: ExternalId,
    transfer_id: String,
    instance: TunnelInstanceRef,
    events: Arc<dyn TransferEventSink>,
    chunk: usize,
) -> TransferExportStream {
    let (output_tx, output_rx) = mpsc::channel(4);
    let cancel = Arc::new(AtomicBool::new(false));
    let task_cancel = Arc::clone(&cancel);
    let task = tokio::spawn(async move {
        let progress = Box::new(TransferProgressReporter {
            events: Arc::clone(&events),
            transfer_id: transfer_id.clone(),
            instance: instance.clone(),
        });
        match provider
            .export_instance(&id, ExportRequest::relay(), progress)
            .await
        {
            Ok(archive) => {
                for part in archive.chunks(chunk) {
                    if task_cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    if output_tx.send(part.to_vec()).await.is_err() {
                        return;
                    }
                }
                if !task_cancel.load(Ordering::SeqCst)
                    && let Ok(callback) = TransferCallbackPayload::progress(
                        transfer_id,
                        instance,
                        Some(100),
                        "exported",
                    )
                {
                    let _ = events.publish(callback).await;
                }
            }
            Err(error) => {
                if !task_cancel.load(Ordering::SeqCst)
                    && let Ok(callback) =
                        TransferCallbackPayload::failed(transfer_id, instance, error.to_string())
                {
                    let _ = events.publish(callback).await;
                }
            }
        }
    });
    TransferExportStream {
        output: Some(output_rx),
        cancel,
        task: Some(task),
    }
}

fn open_import(
    provider: Arc<dyn TransferProvider>,
    id: ExternalId,
    transfer_id: String,
    instance: TunnelInstanceRef,
    events: Arc<dyn TransferEventSink>,
    limits: &TunnelLimits,
) -> TransferImportStream {
    let (input_tx, input_rx) = mpsc::channel(limits.max_in_flight_frames().max(1));
    let (done_tx, done_rx) = mpsc::channel::<Vec<u8>>(1);
    let cancel = Arc::new(AtomicBool::new(false));
    let task_cancel = Arc::clone(&cancel);
    let max_bytes = limits.max_stream_bytes();
    let task = tokio::spawn(async move {
        let result = import_from_chunks(
            ImportTask {
                provider,
                id,
                transfer_id: transfer_id.clone(),
                instance: instance.clone(),
                events: Arc::clone(&events),
                max_bytes,
                cancel: Arc::clone(&task_cancel),
            },
            input_rx,
        )
        .await;
        if task_cancel.load(Ordering::SeqCst) {
            drop(done_tx);
            return;
        }
        let callback = match result {
            Ok(()) => TransferCallbackPayload::completed(transfer_id, instance),
            Err(error) => TransferCallbackPayload::failed(transfer_id, instance, error.to_string()),
        };
        if let Ok(callback) = callback {
            let _ = events.publish(callback).await;
        }
        drop(done_tx);
    });
    TransferImportStream {
        input_tx: Some(input_tx),
        output: Some(done_rx),
        cancel,
        task: Some(task),
    }
}

struct ImportTask {
    provider: Arc<dyn TransferProvider>,
    id: ExternalId,
    transfer_id: String,
    instance: TunnelInstanceRef,
    events: Arc<dyn TransferEventSink>,
    max_bytes: u64,
    cancel: Arc<AtomicBool>,
}

async fn import_from_chunks(
    task: ImportTask,
    mut input: mpsc::Receiver<Vec<u8>>,
) -> Result<(), DomainError> {
    let ImportTask {
        provider,
        id,
        transfer_id,
        instance,
        events,
        max_bytes,
        cancel,
    } = task;
    let mut archive = Vec::new();
    while let Some(chunk) = input.recv().await {
        if cancel.load(Ordering::SeqCst) {
            return Err(DomainError::conflict("the transfer was cancelled"));
        }
        let total = archive.len().saturating_add(chunk.len());
        if u64::try_from(total).unwrap_or(u64::MAX) > max_bytes {
            return Err(DomainError::validation(
                "archive",
                "the transfer archive exceeds the stream byte limit",
            ));
        }
        archive.extend_from_slice(&chunk);
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(DomainError::conflict("the transfer was cancelled"));
    }
    let progress = Box::new(TransferProgressReporter {
        events,
        transfer_id,
        instance,
    });
    provider
        .import_instance(&id, ImportRequest::relay(), &archive, progress)
        .await
}

struct TransferProgressReporter {
    events: Arc<dyn TransferEventSink>,
    transfer_id: String,
    instance: TunnelInstanceRef,
}

#[async_trait]
impl ProgressSink for TransferProgressReporter {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        if let Ok(callback) = TransferCallbackPayload::progress(
            self.transfer_id.clone(),
            self.instance.clone(),
            percent,
            message,
        ) {
            let _ = self.events.publish(callback).await;
        }
    }

    async fn succeeded(&mut self, _id: &ExternalId) {}

    async fn failed(&mut self, _error: &DomainError) {}
}

struct TransferExportStream {
    output: Option<mpsc::Receiver<Vec<u8>>>,
    cancel: Arc<AtomicBool>,
    task: Option<tokio::task::JoinHandle<()>>,
}

#[async_trait]
impl TunnelStream for TransferExportStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let Some(output) = self.output.take() else {
            return Box::pin(futures::stream::empty());
        };
        Box::pin(futures::stream::unfold(output, |mut output| async move {
            output.recv().await.map(|chunk| (chunk, output))
        }))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        let (sender, _receiver) = mpsc::channel(1);
        sender
    }

    async fn close(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.output = None;
    }
}

struct TransferImportStream {
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
    output: Option<mpsc::Receiver<Vec<u8>>>,
    cancel: Arc<AtomicBool>,
    task: Option<tokio::task::JoinHandle<()>>,
}

#[async_trait]
impl TunnelStream for TransferImportStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let Some(output) = self.output.take() else {
            return Box::pin(futures::stream::empty());
        };
        Box::pin(futures::stream::unfold(output, |mut output| async move {
            output.recv().await.map(|chunk| (chunk, output))
        }))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input_tx.take().unwrap_or_else(|| {
            let (sender, _receiver) = mpsc::channel(1);
            sender
        })
    }

    async fn close(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.input_tx = None;
        self.output = None;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use futures::StreamExt;
    use leaf_kernel::grants::GrantInstance;
    use node_protocol::transfer::{TransferCallbackPayload, TransferCallbackPhase};

    use super::*;
    use crate::kind::InstanceKind;
    use crate::mock::MockProvider;
    use crate::provider::{ExternalId, InstanceProvider, ProgressSink};
    use crate::registry::ProviderRegistry;
    use crate::spec::InstanceSpec;
    use crate::state::InstanceState;
    use crate::tunnel::{TunnelAttachment, TunnelKind, TunnelLimits, TunnelRequest};

    #[derive(Default)]
    struct RecordingEvents {
        callbacks: Mutex<Vec<TransferCallbackPayload>>,
    }

    impl RecordingEvents {
        fn callbacks(&self) -> Vec<TransferCallbackPayload> {
            self.callbacks
                .lock()
                .expect("the recording lock is not poisoned")
                .clone()
        }
    }

    #[async_trait]
    impl TransferEventSink for RecordingEvents {
        async fn publish(&self, callback: TransferCallbackPayload) -> Result<(), DomainError> {
            self.callbacks
                .lock()
                .expect("the recording lock is not poisoned")
                .push(callback);
            Ok(())
        }
    }

    struct NullProgress;

    #[async_trait]
    impl ProgressSink for NullProgress {
        async fn step(&mut self, _message: &str, _percent: Option<u32>) {}
        async fn succeeded(&mut self, _id: &ExternalId) {}
        async fn failed(&mut self, _error: &DomainError) {}
    }

    async fn registry_with_mock() -> (Arc<ProviderRegistry>, Arc<MockProvider>, String) {
        let mock = Arc::new(MockProvider::every_kind());
        let spec = InstanceSpec::new(
            InstanceKind::Container,
            1,
            512,
            5,
            "alpine",
            BTreeMap::new(),
        )
        .expect("a valid spec");
        let id = InstanceProvider::create(mock.as_ref(), spec, Box::new(NullProgress))
            .await
            .expect("the mock creates the instance");
        let mut registry = ProviderRegistry::new();
        registry
            .register_with_capabilities(Arc::clone(&mock))
            .expect("a free kind");
        (Arc::new(registry), mock, id.as_str().to_owned())
    }

    fn request(stream_id: u32, id: &str, transfer_id: &str) -> TunnelRequest {
        TunnelRequest::new(stream_id, TunnelKind::Transfer, "token")
            .expect("a valid request")
            .with_instance(GrantInstance::new("container", id).expect("a valid instance"))
            .with_resource(transfer_id)
            .expect("a valid resource")
    }

    async fn drain_archive(output: &mut (impl futures::Stream<Item = Vec<u8>> + Unpin)) -> Vec<u8> {
        let mut archive = Vec::new();
        while let Some(chunk) = output.next().await {
            archive.extend_from_slice(&chunk);
        }
        archive
    }

    #[test]
    fn a_direct_node_to_node_transfer_route_is_refused() {
        let error = TransferRoute::Direct {
            target_node: "node-b".to_owned(),
        }
        .authorize()
        .expect_err("direct node-to-node transfers are refused");
        assert_eq!(error, DomainError::Forbidden);
        TransferRoute::PanelRelay
            .authorize()
            .expect("the panel relay is allowed");
    }

    #[tokio::test]
    async fn export_streams_bounded_chunks_and_reports_progress() {
        let (registry, _mock, id) = registry_with_mock().await;
        let events = Arc::new(RecordingEvents::default());
        let attachment = TransferTunnelAttachment::new(Arc::clone(&registry), events.clone());
        let limits = TunnelLimits::default()
            .with_max_frame_bytes(16)
            .expect("a valid frame bound");
        let mut stream = attachment
            .open(
                &request(1, &id, "transfer-1"),
                crate::grants::TRANSFER_EXPORT_ACTION,
                &limits,
            )
            .await
            .expect("opens the export stream");
        let mut output = stream.take_output();
        let mut archive = Vec::new();
        while let Some(chunk) = output.next().await {
            assert!(
                chunk.len() <= 16,
                "chunk of {} bytes exceeds the frame bound",
                chunk.len()
            );
            assert!(!chunk.is_empty(), "an empty chunk is not emitted");
            archive.extend_from_slice(&chunk);
        }
        assert!(!archive.is_empty(), "the export produced an archive");

        let callbacks = events.callbacks();
        assert!(
            callbacks
                .iter()
                .any(|callback| callback.phase() == TransferCallbackPhase::Progress),
            "expected progress callbacks, got {callbacks:?}"
        );
        assert!(
            callbacks
                .iter()
                .all(|callback| callback.transfer_id() == "transfer-1"),
            "every callback names the transfer: {callbacks:?}"
        );
    }

    #[tokio::test]
    async fn import_accepts_bounded_chunks_and_emits_a_completion_callback() {
        let (source_registry, _source_mock, id) = registry_with_mock().await;
        let limits = TunnelLimits::default();
        let export_events = Arc::new(RecordingEvents::default());
        let export_attachment =
            TransferTunnelAttachment::new(Arc::clone(&source_registry), export_events);
        let mut export = export_attachment
            .open(
                &request(1, &id, "transfer-1"),
                crate::grants::TRANSFER_EXPORT_ACTION,
                &limits,
            )
            .await
            .expect("opens the export stream");
        let mut output = export.take_output();
        let archive = drain_archive(&mut output).await;
        assert_ne!(archive, Vec::<u8>::new());

        let target_mock = Arc::new(MockProvider::every_kind());
        let mut target_registry = ProviderRegistry::new();
        target_registry
            .register_with_capabilities(Arc::clone(&target_mock))
            .expect("a free kind");
        let target_registry = Arc::new(target_registry);
        let target_events = Arc::new(RecordingEvents::default());
        let import_attachment =
            TransferTunnelAttachment::new(target_registry, target_events.clone());
        let imported = "mock-imported";
        let mut import = import_attachment
            .open(
                &request(2, imported, "transfer-1"),
                crate::grants::TRANSFER_IMPORT_ACTION,
                &limits,
            )
            .await
            .expect("opens the import stream");
        let input = import.take_input();
        let mut done = import.take_output();
        for part in archive.chunks(7) {
            input.send(part.to_vec()).await.expect("sends a chunk");
        }
        drop(input);
        while done.next().await.is_some() {}

        let callbacks = target_events.callbacks();
        assert!(
            callbacks
                .iter()
                .any(|callback| callback.phase() == TransferCallbackPhase::Completed),
            "expected a completion callback, got {callbacks:?}"
        );
        let status = InstanceProvider::status(target_mock.as_ref(), &ExternalId::new(imported))
            .await
            .expect("the imported instance exists");
        assert_eq!(status, InstanceState::Running);
    }

    #[tokio::test]
    async fn closing_an_export_stream_stops_chunks_and_leaves_the_source_intact() {
        let (registry, mock, id) = registry_with_mock().await;
        let events = Arc::new(RecordingEvents::default());
        let attachment = TransferTunnelAttachment::new(Arc::clone(&registry), events.clone());
        let limits = TunnelLimits::default()
            .with_max_frame_bytes(4)
            .expect("a valid frame bound");
        let mut stream = attachment
            .open(
                &request(1, &id, "transfer-1"),
                crate::grants::TRANSFER_EXPORT_ACTION,
                &limits,
            )
            .await
            .expect("opens the export stream");
        let mut output = stream.take_output();
        let first = output.next().await.expect("a first chunk");
        assert_ne!(first, Vec::<u8>::new());
        stream.close().await;
        while output.next().await.is_some() {}
        assert!(
            events
                .callbacks()
                .iter()
                .all(|callback| callback.phase() != TransferCallbackPhase::Completed),
            "a cancelled export never reports completion"
        );
        InstanceProvider::status(mock.as_ref(), &ExternalId::new(&id))
            .await
            .expect("the source instance is intact");
    }

    #[tokio::test]
    async fn closing_an_import_stream_before_input_ends_leaves_the_target_untouched() {
        let (registry, _mock, _id) = registry_with_mock().await;
        let target_mock = Arc::new(MockProvider::every_kind());
        let mut target_registry = ProviderRegistry::new();
        target_registry
            .register_with_capabilities(Arc::clone(&target_mock))
            .expect("a free kind");
        let target_events = Arc::new(RecordingEvents::default());
        let attachment =
            TransferTunnelAttachment::new(Arc::new(target_registry), target_events.clone());
        let imported = "mock-cancelled";
        let mut import = attachment
            .open(
                &request(2, imported, "transfer-1"),
                crate::grants::TRANSFER_IMPORT_ACTION,
                &TunnelLimits::default(),
            )
            .await
            .expect("opens the import stream");
        let input = import.take_input();
        let mut done = import.take_output();
        input
            .send(b"partial archive".to_vec())
            .await
            .expect("sends a partial chunk");
        import.close().await;
        drop(input);
        while done.next().await.is_some() {}
        assert!(
            target_events
                .callbacks()
                .iter()
                .all(|callback| callback.phase() != TransferCallbackPhase::Completed),
            "a cancelled import never reports completion"
        );
        assert!(
            InstanceProvider::status(target_mock.as_ref(), &ExternalId::new(imported))
                .await
                .is_err(),
            "the target has no imported instance"
        );
        drop(registry);
    }
}
