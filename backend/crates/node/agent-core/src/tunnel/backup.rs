//! The node-side backup tunnel attachment: streamed archive downloads and
//! checksum-verified uploads over the unified tunnel.
//!
//! A backup stream carries one archive for one instance and one
//! [`BackupTunnelTarget`] bound into the panel-signed capability. Downloads
//! emit bounded binary chunks and stop when the stream is cancelled. Uploads
//! accept bounded chunks, hash them as they arrive, and commit the archive
//! through the provider only when the stream ends and the SHA-256 checksum
//! matches the expected value; a mismatch or cancellation discards the
//! partial archive.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use leaf_kernel::error::DomainError;
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc};

use super::{TunnelAttachment, TunnelLimits, TunnelRequest, TunnelStream};
use crate::backups::{BackupChunkStream, BackupProvider, BackupTunnelTarget, BackupUploadSink};
use crate::backups::{CreateBackupRequest, DownloadBackupRequest};
use crate::grants::{BACKUP_DOWNLOAD_ACTION, BACKUP_UPLOAD_ACTION};
use crate::kind::InstanceKind;
use crate::provider::ExternalId;
use crate::registry::ProviderRegistry;

/// Opens backup tunnel streams over the node's provider registry.
pub struct BackupTunnelAttachment {
    registry: Arc<ProviderRegistry>,
}

impl BackupTunnelAttachment {
    /// Build the attachment over the node's provider registry.
    #[must_use]
    pub fn new(registry: Arc<ProviderRegistry>) -> Self {
        Self { registry }
    }
}

#[async_trait]
impl TunnelAttachment for BackupTunnelAttachment {
    async fn open(
        &self,
        request: &TunnelRequest,
        action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError> {
        let instance = request.instance().ok_or_else(|| {
            DomainError::validation("instance", "a backup stream needs an instance binding")
        })?;
        let kind: InstanceKind = instance.kind().parse()?;
        let id = ExternalId::new(instance.id());
        let provider = self.registry.for_instance(&id).await?;
        if !provider.kinds().contains(&kind) {
            return Err(DomainError::not_found("instance"));
        }
        let backups = self.registry.backups_for_instance(&id).await?;
        let resource = request
            .resource()
            .ok_or_else(|| DomainError::validation("resource", "a backup stream needs a target"))?;
        let target = BackupTunnelTarget::decode(resource)?;
        let chunk = limits.max_frame_bytes().max(1);
        match action {
            BACKUP_DOWNLOAD_ACTION => open_download(backups, id, target, chunk).await,
            BACKUP_UPLOAD_ACTION => open_upload(backups, id, target, request.size(), limits).await,
            _ => Err(DomainError::Forbidden),
        }
    }
}

async fn open_download(
    backups: Arc<dyn BackupProvider>,
    id: ExternalId,
    target: BackupTunnelTarget,
    chunk: usize,
) -> Result<Box<dyn TunnelStream>, DomainError> {
    let store = target.store()?;
    let source = backups
        .stream_backup_download(
            &id,
            DownloadBackupRequest {
                backup_id: target.backup_id().to_owned(),
                store,
            },
        )
        .await?;
    Ok(Box::new(BackupDownloadStream::new(source, chunk)))
}

async fn open_upload(
    backups: Arc<dyn BackupProvider>,
    id: ExternalId,
    target: BackupTunnelTarget,
    request_size: Option<u64>,
    limits: &TunnelLimits,
) -> Result<Box<dyn TunnelStream>, DomainError> {
    let expected = target
        .checksum()
        .ok_or_else(|| {
            DomainError::validation("checksum", "a streamed backup upload needs a checksum")
        })?
        .to_owned();
    let store = target.store()?;
    let request = CreateBackupRequest {
        backup_id: target.backup_id().to_owned(),
        name: target.backup_id().to_owned(),
        ignored_files: Vec::new(),
        include_configuration: false,
        configuration: Vec::new(),
        store,
    };
    let sink = backups.stream_backup_upload(&id, request).await?;
    let limit = request_size
        .filter(|size| *size > 0)
        .map_or(limits.max_stream_bytes(), |size| {
            size.min(limits.max_stream_bytes())
        });
    let (input_tx, input_rx) = mpsc::channel(limits.max_in_flight_frames().max(1));
    Ok(Box::new(BackupUploadStream::new(
        sink, expected, limit, input_tx, input_rx,
    )))
}

struct BackupDownloadStream {
    source: Option<BackupChunkStream>,
    chunk: usize,
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
}

impl BackupDownloadStream {
    fn new(source: BackupChunkStream, chunk: usize) -> Self {
        let (input_tx, _input_rx) = mpsc::channel(1);
        Self {
            source: Some(source),
            chunk: chunk.max(1),
            input_tx: Some(input_tx),
            cancel: Arc::new(Notify::new()),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}

struct DownloadState {
    source: BackupChunkStream,
    chunk: usize,
    pending: Vec<u8>,
    offset: usize,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
}

#[async_trait]
impl TunnelStream for BackupDownloadStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let Some(source) = self.source.take() else {
            return Box::pin(futures::stream::empty());
        };
        let state = DownloadState {
            source,
            chunk: self.chunk,
            pending: Vec::new(),
            offset: 0,
            cancel: Arc::clone(&self.cancel),
            cancelled: Arc::clone(&self.cancelled),
        };
        Box::pin(futures::stream::unfold(state, download_step))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input_tx.take().unwrap_or_else(|| {
            let (tx, _rx) = mpsc::channel(1);
            tx
        })
    }

    async fn close(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel.notify_one();
        self.input_tx = None;
        self.source = None;
    }
}

async fn download_step(mut state: DownloadState) -> Option<(Vec<u8>, DownloadState)> {
    loop {
        if state.cancelled.load(Ordering::SeqCst) {
            return None;
        }
        if state.offset < state.pending.len() {
            let end = (state.offset + state.chunk).min(state.pending.len());
            let part = state.pending[state.offset..end].to_vec();
            state.offset = end;
            return Some((part, state));
        }
        let cancel = Arc::clone(&state.cancel);
        let next = tokio::select! {
            biased;
            () = cancel.notified() => return None,
            next = state.source.next() => next,
        };
        match next {
            Some(Ok(bytes)) if !bytes.is_empty() => {
                state.pending = bytes;
                state.offset = 0;
            }
            Some(Ok(_)) => {}
            Some(Err(_)) | None => return None,
        }
    }
}

struct BackupUploadStream {
    sink: Option<Box<dyn BackupUploadSink>>,
    expected: String,
    limit: u64,
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
    input_rx: Option<mpsc::Receiver<Vec<u8>>>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
}

impl BackupUploadStream {
    fn new(
        sink: Box<dyn BackupUploadSink>,
        expected: String,
        limit: u64,
        input_tx: mpsc::Sender<Vec<u8>>,
        input_rx: mpsc::Receiver<Vec<u8>>,
    ) -> Self {
        Self {
            sink: Some(sink),
            expected,
            limit,
            input_tx: Some(input_tx),
            input_rx: Some(input_rx),
            cancel: Arc::new(Notify::new()),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}

struct UploadState {
    input: Option<mpsc::Receiver<Vec<u8>>>,
    sink: Option<Box<dyn BackupUploadSink>>,
    expected: String,
    limit: u64,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    done: bool,
}

#[async_trait]
impl TunnelStream for BackupUploadStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let Some(input) = self.input_rx.take() else {
            return Box::pin(futures::stream::empty());
        };
        let state = UploadState {
            input: Some(input),
            sink: self.sink.take(),
            expected: self.expected.clone(),
            limit: self.limit,
            cancel: Arc::clone(&self.cancel),
            cancelled: Arc::clone(&self.cancelled),
            done: false,
        };
        Box::pin(futures::stream::unfold(state, upload_step))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input_tx.take().unwrap_or_else(|| {
            let (tx, _rx) = mpsc::channel(1);
            tx
        })
    }

    async fn close(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel.notify_one();
        self.input_tx = None;
        self.input_rx = None;
    }
}

async fn upload_step(mut state: UploadState) -> Option<(Vec<u8>, UploadState)> {
    if state.done {
        return None;
    }
    state.done = true;
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;

    loop {
        if state.cancelled.load(Ordering::SeqCst) {
            discard_sink(state.sink.take()).await;
            state.input = None;
            return None;
        }
        let cancel = Arc::clone(&state.cancel);
        let next = {
            let Some(input) = state.input.as_mut() else {
                break;
            };
            tokio::select! {
                biased;
                () = cancel.notified() => None,
                next = input.recv() => Some(next),
            }
        };
        match next {
            None => {
                if state.cancelled.load(Ordering::SeqCst) {
                    discard_sink(state.sink.take()).await;
                    state.input = None;
                    return None;
                }
                state.input = None;
                break;
            }
            Some(None) => {
                state.input = None;
                break;
            }
            Some(Some(chunk)) => {
                let new_size = size.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
                if new_size > state.limit {
                    discard_sink(state.sink.take()).await;
                    state.input = None;
                    return Some((
                        upload_failure(
                            "too_large",
                            format!("the archive exceeds the {} byte limit", state.limit),
                        ),
                        state,
                    ));
                }
                hasher.update(&chunk);
                size = new_size;
                if let Some(sink) = state.sink.as_mut()
                    && let Err(error) = sink.write(&chunk).await
                {
                    discard_sink(state.sink.take()).await;
                    state.input = None;
                    return Some((upload_failure("write_failed", error.to_string()), state));
                }
            }
        }
    }

    let checksum = hex_encode(&hasher.finalize());
    if !checksum.eq_ignore_ascii_case(&state.expected) {
        discard_sink(state.sink.take()).await;
        return Some((
            upload_failure(
                "checksum_mismatch",
                "the archive checksum does not match the expected value",
            ),
            state,
        ));
    }
    let Some(sink) = state.sink.take() else {
        return Some((
            upload_failure("write_failed", "the upload sink is gone"),
            state,
        ));
    };
    let frame = match sink.commit().await {
        Ok(archive) => upload_success(&archive, &checksum, size),
        Err(error) => upload_failure("store_failed", error.to_string()),
    };
    Some((frame, state))
}

async fn discard_sink(sink: Option<Box<dyn BackupUploadSink>>) {
    if let Some(sink) = sink {
        sink.discard().await;
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

fn upload_success(
    archive: &crate::backups::BackupArchive,
    checksum: &str,
    size_bytes: u64,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ok": true,
        "backup_id": archive.backup_id,
        "status": "successful",
        "checksum": checksum,
        "size_bytes": size_bytes,
        "location": archive.location,
    }))
    .unwrap_or_default()
}

fn upload_failure(code: &str, message: impl Into<String>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ok": false,
        "code": code,
        "message": message.into(),
    }))
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use jiff::Timestamp;
    use leaf_kernel::clock::FixedClock;
    use leaf_kernel::grants::{GrantClaims, GrantInstance, GrantPublicKey};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::backups::{BackupStore, STORE_NODE_LOCAL};
    use crate::grants::{NODE_GRANT_AUDIENCE, NodeGrantAuthority};
    use crate::mock::MockProvider;
    use crate::provider::{InstanceProvider, RecordingSink, spec};
    use crate::tunnel::{TunnelCloseReason, TunnelKind, TunnelLimits, TunnelManager, TunnelOutput};

    const NODE: &str = "node-1";

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid timestamp")
    }

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[9; 32])
    }

    fn public_key(key: &SigningKey) -> GrantPublicKey {
        GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
    }

    struct Fixture {
        provider: Arc<MockProvider>,
        backups: Arc<dyn BackupProvider>,
        id: ExternalId,
        key: SigningKey,
        store: BackupStore,
        payload: Vec<u8>,
    }

    async fn fixture() -> Fixture {
        let provider = Arc::new(MockProvider::every_kind());
        let id = InstanceProvider::create(
            provider.as_ref(),
            spec(InstanceKind::Container),
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the mock creates an instance");
        let backups: Arc<dyn BackupProvider> = Arc::clone(&provider) as Arc<dyn BackupProvider>;
        let store = BackupStore::new(
            STORE_NODE_LOCAL,
            BTreeMap::from([("directory".to_owned(), "/backups".to_owned())]),
            "",
        )
        .expect("a store");
        let configuration = b"{\"name\":\"server\"}".to_vec();
        let archive = backups
            .create_backup(
                &id,
                CreateBackupRequest {
                    backup_id: "backup-1".to_owned(),
                    name: "nightly".to_owned(),
                    ignored_files: Vec::new(),
                    include_configuration: true,
                    configuration: configuration.clone(),
                    store: store.clone(),
                },
                Box::new(crate::backups::RecordingBackupSink::default()),
            )
            .await
            .expect("the mock creates the backup");
        let mut payload = format!("mock-backup:{}:backup-1", id.as_str()).into_bytes();
        payload.extend_from_slice(&configuration);
        assert_eq!(archive.location, "/backups/backup-1.tar.gz");
        Fixture {
            provider,
            backups,
            id,
            key: signing_key(),
            store: BackupStore::new(
                STORE_NODE_LOCAL,
                BTreeMap::from([("directory".to_owned(), "/backups".to_owned())]),
                archive.location,
            )
            .expect("a located store"),
            payload,
        }
    }

    impl Fixture {
        fn registry(&self) -> Arc<ProviderRegistry> {
            let mut registry = ProviderRegistry::new();
            registry
                .register_with_capabilities(Arc::clone(&self.provider))
                .expect("the mock serves every kind");
            Arc::new(registry)
        }

        fn manager(&self, limits: TunnelLimits) -> TunnelManager {
            TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
                .with_authority(Arc::new(
                    NodeGrantAuthority::for_node(public_key(&self.key), NODE)
                        .expect("a valid authority"),
                ))
                .with_attachment(
                    TunnelKind::Backup,
                    Arc::new(BackupTunnelAttachment::new(self.registry())),
                )
                .with_limits(limits)
        }

        fn instance(&self) -> GrantInstance {
            GrantInstance::new("container", self.id.as_str()).expect("a valid instance")
        }

        fn target(&self, checksum: Option<String>) -> String {
            self.target_named("backup-1", checksum)
        }

        fn target_named(&self, backup_id: &str, checksum: Option<String>) -> String {
            BackupTunnelTarget::new(backup_id, checksum, &self.store)
                .expect("a valid target")
                .encode()
                .expect("encoded")
        }

        fn token(&self, action: &str, resource: &str, max_size: u64) -> String {
            GrantClaims::new(NODE_GRANT_AUDIENCE, NODE, action, 1_000, 1_600)
                .expect("valid claims")
                .with_instance(self.instance())
                .with_resource(resource)
                .expect("a resource")
                .with_max_size(max_size)
                .single_use()
                .sign(&self.key)
                .expect("signs")
        }

        fn request(&self, stream_id: u32, token: &str, resource: &str, size: u64) -> TunnelRequest {
            TunnelRequest::new(stream_id, TunnelKind::Backup, token)
                .expect("a valid request")
                .with_instance(self.instance())
                .with_resource(resource)
                .expect("a resource")
                .with_size(size)
        }
    }

    async fn next_data(handle: &mut crate::tunnel::TunnelHandle) -> Vec<u8> {
        match handle.next_output().await {
            Some(TunnelOutput::Data(data)) => data,
            other => panic!("expected data, got {other:?}"),
        }
    }

    async fn next_closed(handle: &mut crate::tunnel::TunnelHandle) -> TunnelCloseReason {
        match handle.next_output().await {
            Some(TunnelOutput::Closed(reason)) => reason,
            other => panic!("expected a closed stream, got {other:?}"),
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        hex_encode(&Sha256::digest(bytes))
    }

    #[tokio::test]
    async fn backup_download_streams_bounded_binary_chunks_and_progress() {
        let fixture = fixture().await;
        let limits = TunnelLimits::default()
            .with_max_frame_bytes(4)
            .expect("a valid frame bound");
        let manager = fixture.manager(limits);
        let resource = fixture.target(None);
        let token = fixture.token(BACKUP_DOWNLOAD_ACTION, &resource, 1_024);
        let mut handle = manager
            .open(fixture.request(1, &token, &resource, 1_024), at(1_100))
            .await
            .expect("opens the download");
        let mut received = Vec::new();
        loop {
            match handle.next_output().await {
                Some(TunnelOutput::Data(chunk)) => {
                    assert!(chunk.len() <= 4, "bounded frame: {}", chunk.len());
                    received.extend_from_slice(&chunk);
                }
                Some(TunnelOutput::Closed(reason)) => {
                    assert_eq!(reason, TunnelCloseReason::Completed);
                    break;
                }
                None => panic!("the stream ended without a close reason"),
            }
        }
        assert_eq!(received, fixture.payload);
        assert!(
            received.starts_with(b"mock-backup:"),
            "the archive travels as raw bytes, not JSON or base64"
        );
        let audit = manager.closed_event(1).await.expect("audited");
        assert_eq!(
            audit.bytes_out,
            u64::try_from(fixture.payload.len()).expect("size"),
            "progress is recorded in the stream audit"
        );
    }

    #[tokio::test]
    async fn backup_download_cancellation_stops_the_stream() {
        let fixture = fixture().await;
        let limits = TunnelLimits::default()
            .with_max_frame_bytes(4)
            .expect("a valid frame bound")
            .with_max_in_flight_frames(1)
            .expect("a valid queue bound");
        let manager = fixture.manager(limits);
        let resource = fixture.target(None);
        let token = fixture.token(BACKUP_DOWNLOAD_ACTION, &resource, 1_024);
        let mut handle = manager
            .open(fixture.request(2, &token, &resource, 1_024), at(1_100))
            .await
            .expect("opens the download");
        let first = next_data(&mut handle).await;
        assert_eq!(first.len(), 4);
        manager.cancel(2).expect("cancels the stream");
        let mut received = first.len();
        loop {
            match handle.next_output().await {
                Some(TunnelOutput::Data(chunk)) => received += chunk.len(),
                Some(TunnelOutput::Closed(reason)) => {
                    assert_eq!(reason, TunnelCloseReason::Cancelled);
                    break;
                }
                None => panic!("the stream ended without a close reason"),
            }
        }
        assert!(
            received < fixture.payload.len(),
            "cancellation stops the node reading: {received} of {}",
            fixture.payload.len()
        );
        let audit = manager.closed_event(2).await.expect("audited");
        assert_eq!(audit.reason, TunnelCloseReason::Cancelled);
    }

    #[tokio::test]
    async fn backup_upload_verifies_checksum_and_commits_on_match() {
        let fixture = fixture().await;
        let limits = TunnelLimits::default();
        let manager = fixture.manager(limits);
        let checksum = sha256_hex(&fixture.payload);
        let resource = fixture.target_named("backup-2", Some(checksum.clone()));
        let token = fixture.token(BACKUP_UPLOAD_ACTION, &resource, 4_096);
        let mut handle = manager
            .open(fixture.request(3, &token, &resource, 4_096), at(1_100))
            .await
            .expect("opens the upload");
        for chunk in fixture.payload.chunks(5) {
            manager.send_input(3, chunk).expect("a chunk");
        }
        manager.finish_input(3).expect("ends the input");
        let frame = next_data(&mut handle).await;
        let status: serde_json::Value = serde_json::from_slice(&frame).expect("a status frame");
        assert_eq!(status["ok"], true, "{status}");
        assert_eq!(status["checksum"], checksum.as_str());
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);
        let stored = fixture
            .backups
            .download_backup(
                &fixture.id,
                DownloadBackupRequest {
                    backup_id: "backup-2".to_owned(),
                    store: fixture.store.clone(),
                },
            )
            .await
            .expect("the archive is committed");
        assert_eq!(stored, fixture.payload);
        let audit = manager.closed_event(3).await.expect("audited");
        assert_eq!(
            audit.bytes_in,
            u64::try_from(fixture.payload.len()).expect("size")
        );
    }

    #[tokio::test]
    async fn backup_upload_checksum_mismatch_does_not_commit() {
        let fixture = fixture().await;
        let manager = fixture.manager(TunnelLimits::default());
        let resource = fixture.target_named("backup-2", Some("0".repeat(64)));
        let token = fixture.token(BACKUP_UPLOAD_ACTION, &resource, 4_096);
        let mut handle = manager
            .open(fixture.request(4, &token, &resource, 4_096), at(1_100))
            .await
            .expect("opens the upload");
        manager.send_input(4, &fixture.payload).expect("a chunk");
        manager.finish_input(4).expect("ends the input");
        let frame = next_data(&mut handle).await;
        let status: serde_json::Value = serde_json::from_slice(&frame).expect("a status frame");
        assert_eq!(status["ok"], false, "{status}");
        assert_eq!(status["code"], "checksum_mismatch", "{status}");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);
        let error = fixture
            .backups
            .download_backup(
                &fixture.id,
                DownloadBackupRequest {
                    backup_id: "backup-2".to_owned(),
                    store: fixture.store.clone(),
                },
            )
            .await
            .expect_err("the partial archive is not committed");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn backup_upload_cancel_discards_the_partial_archive() {
        let fixture = fixture().await;
        let manager = fixture.manager(TunnelLimits::default());
        let checksum = sha256_hex(&fixture.payload);
        let resource = fixture.target_named("backup-2", Some(checksum));
        let token = fixture.token(BACKUP_UPLOAD_ACTION, &resource, 4_096);
        let mut handle = manager
            .open(fixture.request(5, &token, &resource, 4_096), at(1_100))
            .await
            .expect("opens the upload");
        manager
            .send_input(5, &fixture.payload[..4])
            .expect("a partial chunk");
        manager.cancel(5).expect("cancels the upload");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Cancelled);
        let error = fixture
            .backups
            .download_backup(
                &fixture.id,
                DownloadBackupRequest {
                    backup_id: "backup-2".to_owned(),
                    store: fixture.store.clone(),
                },
            )
            .await
            .expect_err("a cancelled upload commits nothing");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn backup_upload_over_the_byte_limit_commits_nothing() {
        let fixture = fixture().await;
        let manager = fixture.manager(TunnelLimits::default());
        let checksum = sha256_hex(&fixture.payload);
        let resource = fixture.target_named("backup-2", Some(checksum));
        let token = fixture.token(BACKUP_UPLOAD_ACTION, &resource, 4);
        let mut handle = manager
            .open(fixture.request(6, &token, &resource, 4), at(1_100))
            .await
            .expect("opens the upload");
        manager
            .send_input(6, &fixture.payload)
            .expect("an oversized chunk");
        manager.finish_input(6).expect("ends the input");
        let frame = next_data(&mut handle).await;
        let status: serde_json::Value = serde_json::from_slice(&frame).expect("a status frame");
        assert_eq!(status["ok"], false, "{status}");
        assert_eq!(status["code"], "too_large", "{status}");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);
        let error = fixture
            .backups
            .download_backup(
                &fixture.id,
                DownloadBackupRequest {
                    backup_id: "backup-2".to_owned(),
                    store: fixture.store.clone(),
                },
            )
            .await
            .expect_err("an oversized upload commits nothing");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn backup_tunnel_refuses_a_store_with_long_lived_credentials() {
        let fixture = fixture().await;
        let manager = fixture.manager(TunnelLimits::default());
        let store = BackupStore::new(
            "s3",
            BTreeMap::from([
                ("endpoint".to_owned(), "http://127.0.0.1:9000".to_owned()),
                ("bucket".to_owned(), "leaf-backups".to_owned()),
                ("access_key".to_owned(), "AKIAEXAMPLE".to_owned()),
                ("secret_key".to_owned(), "secret".to_owned()),
            ]),
            "backups/backup-1.tar.gz",
        )
        .expect("a store");
        let resource = BackupTunnelTarget::new("backup-1", None, &store)
            .expect("a target")
            .encode()
            .expect("encoded");
        let token = fixture.token(BACKUP_DOWNLOAD_ACTION, &resource, 1_024);
        let error = manager
            .open(fixture.request(7, &token, &resource, 1_024), at(1_100))
            .await
            .expect_err("the node refuses long-lived S3 credentials");
        assert!(
            matches!(error, crate::tunnel::TunnelError::AttachmentUnavailable(_)),
            "{error:?}"
        );
    }
}
