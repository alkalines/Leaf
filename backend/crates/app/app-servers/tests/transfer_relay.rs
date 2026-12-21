//! Panel transfer relay: scoped grants, bounded chunks, progress, cancellation,
//! direct-target refusal, and the scoped object-store path.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use app_servers::NodePqKeySource;
use app_servers::transfer_relay::{
    ObjectStoreTransfer, PanelTransferRelay, TRANSFER_FRAME_BYTES, TransferBytePath,
    TransferCancel, TransferObjectStore, TransferProgress, TransferProgressSink, TransferRelay,
    TransferRelayRequest,
};
use app_tunnel::{TunnelFrame, TunnelStream, TunnelTransport, TunnelTransportRequest};
use async_trait::async_trait;
use domain_nodes::gateway::InstanceRef;
use domain_nodes::grants::{GrantRequest, NodeGrantSigner, TransferGrantAction};
use domain_nodes::{InstanceKind, NodePqPublicKey};
use ed25519_dalek::SigningKey;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::grants::{GrantClaims, GrantError, GrantReplayGuard};
use leaf_kernel::id::{NodeId, ServerId, TransferId};
use tokio::sync::Notify;

struct TestSigner {
    key: SigningKey,
}

#[async_trait]
impl NodeGrantSigner for TestSigner {
    async fn sign_grant(&self, claims: &GrantClaims) -> Result<String, DomainError> {
        claims
            .sign(&self.key)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }
}

struct FixedKeys {
    key: NodePqPublicKey,
}

#[async_trait]
impl NodePqKeySource for FixedKeys {
    async fn public_key(&self, _node: NodeId) -> Result<NodePqPublicKey, DomainError> {
        Ok(self.key.clone())
    }
}

struct RecordingProgress {
    updates: Arc<Mutex<Vec<TransferProgress>>>,
}

#[async_trait]
impl TransferProgressSink for RecordingProgress {
    async fn progress(&mut self, progress: TransferProgress) {
        self.updates
            .lock()
            .expect("the progress lock is not poisoned")
            .push(progress);
    }
}

struct SourceStream {
    frames: Mutex<VecDeque<TunnelFrame>>,
    cancelled: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    notify: Notify,
}

impl SourceStream {
    fn new(frames: Vec<TunnelFrame>, cancelled: Arc<AtomicBool>, closed: Arc<AtomicBool>) -> Self {
        Self {
            frames: Mutex::new(frames.into()),
            cancelled,
            closed,
            notify: Notify::new(),
        }
    }
}

#[async_trait]
impl TunnelStream for SourceStream {
    async fn send_frame(&self, _frame: TunnelFrame) -> Result<(), DomainError> {
        Ok(())
    }

    async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        loop {
            if let Some(frame) = self
                .frames
                .lock()
                .expect("the frame lock is not poisoned")
                .pop_front()
            {
                return Ok(Some(frame));
            }
            if self.cancelled.load(Ordering::SeqCst) {
                return Ok(None);
            }
            self.notify.notified().await;
        }
    }

    async fn close(&self) -> Result<(), DomainError> {
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }
}

struct TargetStream {
    frames: Arc<Mutex<Vec<TunnelFrame>>>,
    notify: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl TargetStream {
    fn new(
        frames: Arc<Mutex<Vec<TunnelFrame>>>,
        notify: Arc<Notify>,
        cancelled: Arc<AtomicBool>,
        closed: Arc<AtomicBool>,
    ) -> Self {
        Self {
            frames,
            notify,
            cancelled,
            closed,
        }
    }
}

#[async_trait]
impl TunnelStream for TargetStream {
    async fn send_frame(&self, frame: TunnelFrame) -> Result<(), DomainError> {
        self.frames
            .lock()
            .expect("the frame lock is not poisoned")
            .push(frame);
        self.notify.notify_waiters();
        Ok(())
    }

    async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        futures::future::pending().await
    }

    async fn close(&self) -> Result<(), DomainError> {
        self.closed.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

struct FakeTransport {
    source: NodeId,
    target: NodeId,
    archive: Vec<u8>,
    include_end_frame: bool,
    requests: Mutex<Vec<TunnelTransportRequest>>,
    source_streams: Mutex<Vec<Arc<SourceStream>>>,
    target_streams: Mutex<Vec<Arc<TargetStream>>>,
    target_frames: Arc<Mutex<Vec<TunnelFrame>>>,
    target_notify: Arc<Notify>,
    cancelled: Arc<Mutex<Vec<bool>>>,
    closed: Arc<Mutex<Vec<bool>>>,
}

impl FakeTransport {
    fn new(source: NodeId, target: NodeId, archive: Vec<u8>) -> Self {
        Self {
            source,
            target,
            archive,
            include_end_frame: true,
            requests: Mutex::new(Vec::new()),
            source_streams: Mutex::new(Vec::new()),
            target_streams: Mutex::new(Vec::new()),
            target_frames: Arc::new(Mutex::new(Vec::new())),
            target_notify: Arc::new(Notify::new()),
            cancelled: Arc::new(Mutex::new(Vec::new())),
            closed: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn without_end_frame(mut self) -> Self {
        self.include_end_frame = false;
        self
    }

    fn requests(&self) -> Vec<TunnelTransportRequest> {
        self.requests
            .lock()
            .expect("the request lock is not poisoned")
            .clone()
    }

    fn target_frames(&self) -> Vec<TunnelFrame> {
        self.target_frames
            .lock()
            .expect("the frame lock is not poisoned")
            .clone()
    }

    fn source_streams(&self) -> Vec<Arc<SourceStream>> {
        self.source_streams
            .lock()
            .expect("the stream lock is not poisoned")
            .clone()
    }
}

#[async_trait]
impl TunnelTransport for FakeTransport {
    async fn open(
        &self,
        request: TunnelTransportRequest,
    ) -> Result<Arc<dyn TunnelStream>, DomainError> {
        self.requests
            .lock()
            .expect("the request lock is not poisoned")
            .push(request.clone());
        if request.node_id() == self.source {
            let mut frames: Vec<TunnelFrame> = self
                .archive
                .chunks(50_000)
                .enumerate()
                .map(|(index, part)| {
                    TunnelFrame::new(u64::try_from(index).unwrap_or(0), part.to_vec(), false)
                })
                .collect();
            if self.include_end_frame {
                frames.push(TunnelFrame::new(
                    u64::try_from(frames.len()).unwrap_or(0),
                    Vec::new(),
                    true,
                ));
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            let closed = Arc::new(AtomicBool::new(false));
            self.cancelled
                .lock()
                .expect("the flag lock is not poisoned")
                .push(false);
            self.closed
                .lock()
                .expect("the flag lock is not poisoned")
                .push(false);
            let stream = Arc::new(SourceStream::new(
                frames,
                Arc::clone(&cancelled),
                Arc::clone(&closed),
            ));
            self.source_streams
                .lock()
                .expect("the stream lock is not poisoned")
                .push(Arc::clone(&stream));
            return Ok(stream);
        }
        if request.node_id() == self.target {
            let cancelled = Arc::new(AtomicBool::new(false));
            let closed = Arc::new(AtomicBool::new(false));
            self.cancelled
                .lock()
                .expect("the flag lock is not poisoned")
                .push(false);
            self.closed
                .lock()
                .expect("the flag lock is not poisoned")
                .push(false);
            let stream = Arc::new(TargetStream::new(
                Arc::clone(&self.target_frames),
                Arc::clone(&self.target_notify),
                cancelled,
                closed,
            ));
            self.target_streams
                .lock()
                .expect("the stream lock is not poisoned")
                .push(Arc::clone(&stream));
            return Ok(stream);
        }
        Err(DomainError::not_found("node"))
    }
}

fn request(
    source: NodeId,
    target: NodeId,
    instance: InstanceRef,
    path: TransferBytePath,
) -> TransferRelayRequest {
    TransferRelayRequest::new(
        TransferId::new(),
        ServerId::new(),
        instance,
        source,
        target,
        vec!["allocation-1".to_owned()],
        path,
    )
    .expect("a valid relay request")
}

fn instance() -> InstanceRef {
    InstanceRef::new(InstanceKind::Container, "leaf-abc").expect("a valid instance")
}

struct Harness {
    relay: PanelTransferRelay,
    transport: Arc<FakeTransport>,
    verifier: domain_nodes::grants::GrantVerifier,
    clock: Arc<FixedClock>,
    source: NodeId,
    target: NodeId,
    progress: Arc<Mutex<Vec<TransferProgress>>>,
}

fn harness(archive: Vec<u8>, include_end_frame: bool) -> Harness {
    let source = NodeId::new();
    let target = NodeId::new();
    let key = SigningKey::from_bytes(&[7; 32]);
    let public = domain_nodes::grants::GrantPublicKey::from_bytes(key.verifying_key().to_bytes());
    let clock = Arc::new(FixedClock::new(
        "2026-12-21T10:00:00Z".parse().expect("a valid instant"),
    ));
    let clock_dyn: Arc<dyn Clock> = clock.clone();
    let keys = Arc::new(FixedKeys {
        key: NodePqPublicKey::from_bytes(vec![9; 32]).expect("a valid key"),
    });
    let transport = Arc::new(if include_end_frame {
        FakeTransport::new(source, target, archive)
    } else {
        FakeTransport::new(source, target, archive).without_end_frame()
    });
    let relay = PanelTransferRelay::new(
        transport.clone(),
        Arc::new(TestSigner { key }),
        keys,
        clock_dyn,
        300,
    )
    .expect("a valid relay");
    let progress = Arc::new(Mutex::new(Vec::new()));
    Harness {
        relay,
        transport,
        verifier: public.verifier().expect("a valid verifier"),
        clock,
        source,
        target,
        progress,
    }
}

fn recording_progress(
    progress: &Arc<Mutex<Vec<TransferProgress>>>,
) -> Box<dyn TransferProgressSink> {
    Box::new(RecordingProgress {
        updates: Arc::clone(progress),
    })
}

fn grant_instance() -> GrantInstance {
    GrantInstance::new("container", "leaf-abc").expect("a valid instance")
}

#[tokio::test]
async fn panel_relay_streams_bounded_chunks_with_progress_and_scoped_grants() {
    let archive = vec![0x5a_u8; 130_000];
    let harness = harness(archive.clone(), true);
    let request = request(
        harness.source,
        harness.target,
        instance(),
        TransferBytePath::PanelRelay,
    );
    let transfer_id = request.transfer_id();

    harness
        .relay
        .relay(
            request,
            TransferCancel::new(),
            recording_progress(&harness.progress),
        )
        .await
        .expect("the transfer relays");

    let frames = harness.transport.target_frames();
    let mut received = Vec::new();
    for frame in &frames {
        assert!(
            frame.data().len() <= TRANSFER_FRAME_BYTES,
            "a relayed chunk exceeds the frame bound"
        );
        received.extend_from_slice(frame.data());
    }
    assert!(frames.last().expect("an end frame").end());
    assert_eq!(
        received, archive,
        "the archive arrives intact on the target"
    );

    let updates = harness
        .progress
        .lock()
        .expect("the progress lock is not poisoned")
        .clone();
    assert!(
        updates.iter().any(|update| update.bytes() > 0),
        "the relay reports byte progress"
    );

    let requests = harness.transport.requests();
    assert_eq!(requests.len(), 2);
    let transfer_id_text = transfer_id.to_string();
    let export = requests
        .iter()
        .find(|request| request.node_id() == harness.source)
        .expect("the source node was asked to export");
    let import = requests
        .iter()
        .find(|request| request.node_id() == harness.target)
        .expect("the target node was asked to import");
    for request in [export, import] {
        assert_eq!(request.kind(), app_tunnel::TunnelKind::Transfer);
        assert_eq!(request.instance(), &grant_instance());
        assert_eq!(request.resource(), Some(transfer_id_text.as_str()));
    }

    let export_claims = harness
        .verifier
        .verify(export.capability_token())
        .expect("the export grant is signed");
    assert_eq!(export_claims.action(), TransferGrantAction::Export.as_str());
    assert_eq!(export_claims.node_id(), harness.source.to_string());
    assert_eq!(export_claims.instance(), Some(&grant_instance()));
    assert_eq!(export_claims.resource(), Some(transfer_id_text.as_str()));
    assert!(export_claims.is_single_use());
    assert_eq!(export_claims.expires_at() - export_claims.issued_at(), 300);

    let import_claims = harness
        .verifier
        .verify(import.capability_token())
        .expect("the import grant is signed");
    assert_eq!(import_claims.action(), TransferGrantAction::Import.as_str());
    assert_eq!(import_claims.node_id(), harness.target.to_string());
    assert_eq!(import_claims.instance(), Some(&grant_instance()));
    assert!(import_claims.is_single_use());

    // A second presentation of the same grant is refused by a node's replay
    // guard, which verifies with public material only.
    let replay = GrantReplayGuard::new();
    let expected = GrantRequest::new("leaf-node", harness.source.to_string(), "transfer.export")
        .expect("a valid request")
        .with_instance(grant_instance())
        .with_resource(transfer_id.to_string())
        .expect("a valid resource");
    let now = harness.clock.now();
    replay
        .authorize(&harness.verifier, export.capability_token(), &expected, now)
        .expect("the first presentation is accepted");
    let refused = replay
        .authorize(&harness.verifier, export.capability_token(), &expected, now)
        .expect_err("a replayed transfer grant is refused");
    assert!(matches!(refused, GrantError::Replayed), "{refused}");
}

#[tokio::test]
async fn cancelling_the_relay_stops_both_streams() {
    let harness = harness(vec![1u8; 100], false);
    let request = request(
        harness.source,
        harness.target,
        instance(),
        TransferBytePath::PanelRelay,
    );
    let cancel = TransferCancel::new();
    let canceller = cancel.clone();
    let transport = Arc::clone(&harness.transport);
    tokio::spawn(async move {
        // Wait until the first chunk reached the target, then cancel.
        loop {
            let notified = transport.target_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !transport.target_frames().is_empty() {
                break;
            }
            notified.await;
        }
        canceller.cancel();
    });
    let result = harness
        .relay
        .relay(request, cancel, recording_progress(&harness.progress))
        .await;
    assert!(
        matches!(result, Err(DomainError::Conflict(_))),
        "the cancelled relay reports a conflict: {result:?}"
    );
    let source = harness
        .transport
        .source_streams()
        .first()
        .expect("a source stream")
        .clone();
    assert!(source.cancelled.load(Ordering::SeqCst));
    assert!(source.closed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_direct_node_to_node_target_is_refused() {
    let harness = harness(vec![1u8; 10], true);
    let target = harness.target;
    let request = request(
        harness.source,
        harness.target,
        instance(),
        TransferBytePath::Direct {
            target_node: target,
        },
    );
    let error = harness
        .relay
        .relay(
            request,
            TransferCancel::new(),
            recording_progress(&harness.progress),
        )
        .await
        .expect_err("a direct node-to-node target is refused");
    assert_eq!(error, DomainError::Forbidden);
    assert!(
        harness.transport.requests().is_empty(),
        "no node connection is opened for a direct target"
    );
}

struct RecordingObjectStore {
    transfers: Mutex<Vec<ObjectStoreTransfer>>,
}

#[async_trait]
impl TransferObjectStore for RecordingObjectStore {
    async fn transfer(&self, transfer: ObjectStoreTransfer) -> Result<(), DomainError> {
        self.transfers
            .lock()
            .expect("the object-store lock is not poisoned")
            .push(transfer);
        Ok(())
    }
}

#[tokio::test]
async fn object_store_path_issues_scoped_expiring_grants_for_each_node() {
    let source = NodeId::new();
    let target = NodeId::new();
    let key = SigningKey::from_bytes(&[7; 32]);
    let public = domain_nodes::grants::GrantPublicKey::from_bytes(key.verifying_key().to_bytes());
    let clock = Arc::new(FixedClock::new(
        "2026-12-21T10:00:00Z".parse().expect("a valid instant"),
    ));
    let clock_dyn: Arc<dyn Clock> = clock.clone();
    let transport = Arc::new(FakeTransport::new(source, target, Vec::new()));
    let store = Arc::new(RecordingObjectStore {
        transfers: Mutex::new(Vec::new()),
    });
    let relay = PanelTransferRelay::new(
        transport,
        Arc::new(TestSigner { key }),
        Arc::new(FixedKeys {
            key: NodePqPublicKey::from_bytes(vec![9; 32]).expect("a valid key"),
        }),
        clock_dyn,
        300,
    )
    .expect("a valid relay")
    .with_object_store(store.clone())
    .with_max_transfer_bytes(4_096)
    .expect("a valid size cap");
    let verifier = public.verifier().expect("a valid verifier");
    let progress = Arc::new(Mutex::new(Vec::new()));
    let request = request(source, target, instance(), TransferBytePath::ObjectStore);
    let transfer_id = request.transfer_id();

    relay
        .relay(
            request,
            TransferCancel::new(),
            recording_progress(&progress),
        )
        .await
        .expect("the object-store path succeeds");

    let transfers = store
        .transfers
        .lock()
        .expect("the object-store lock is not poisoned")
        .clone();
    assert_eq!(transfers.len(), 1);
    let transfer = &transfers[0];
    assert_eq!(transfer.source_node(), source);
    assert_eq!(transfer.target_node(), target);
    assert_eq_grants(transfer, &verifier, &clock, source, target, transfer_id);
}

fn assert_eq_grants(
    transfer: &ObjectStoreTransfer,
    verifier: &domain_nodes::grants::GrantVerifier,
    clock: &FixedClock,
    source: NodeId,
    target: NodeId,
    transfer_id: TransferId,
) {
    let object_key = transfer.object_key().to_owned();
    assert!(
        object_key.contains(&transfer_id.to_string()),
        "the object key is scoped to the transfer: {object_key}"
    );
    let source_claims = verifier
        .verify(&transfer.source_grant().token)
        .expect("the source grant is signed");
    assert_eq!(source_claims.action(), "transfer.object.put");
    assert_eq!(source_claims.node_id(), source.to_string());
    assert_eq!(source_claims.instance(), Some(&grant_instance()));
    assert_eq!(source_claims.resource(), Some(object_key.as_str()));
    assert_eq!(source_claims.max_size(), Some(4_096));
    assert!(source_claims.is_single_use());
    assert_eq!(source_claims.expires_at() - source_claims.issued_at(), 300);

    let target_claims = verifier
        .verify(&transfer.target_grant().token)
        .expect("the target grant is signed");
    assert_eq!(target_claims.action(), "transfer.object.get");
    assert_eq!(target_claims.node_id(), target.to_string());
    assert_eq!(target_claims.instance(), Some(&grant_instance()));
    assert_eq!(target_claims.resource(), Some(object_key.as_str()));
    assert!(target_claims.is_single_use());

    let request = GrantRequest::new("leaf-node", source.to_string(), "transfer.object.put")
        .expect("a valid request")
        .with_instance(grant_instance())
        .with_resource(object_key.as_str())
        .expect("a valid resource")
        .with_size(1_024);
    let expired = clock.now() + jiff::SignedDuration::from_secs(301);
    let refused = verifier
        .authorize(&transfer.source_grant().token, &request, expired)
        .expect_err("an expired object grant is refused");
    assert!(matches!(refused, GrantError::Expired), "{refused}");
}
