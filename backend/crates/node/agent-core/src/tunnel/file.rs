//! The node-side file tunnel attachment: bounded reads and atomic uploads over
//! the unified tunnel.
//!
//! A file stream carries either a download (`file.download`) or an upload
//! (`file.upload`) for one instance and one confined [`RootPath`]. Downloads
//! are emitted in bounded chunks; uploads accumulate bounded chunks, refuse a
//! stream that exceeds the node upload limit or the grant's cap, and commit a
//! temp file in the instance root only after the panel ends the input.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use async_trait::async_trait;
use futures::Stream;
use leaf_kernel::error::DomainError;
use tokio::sync::{Notify, mpsc};

use super::{TunnelAttachment, TunnelLimits, TunnelRequest, TunnelStream};
use crate::files::{
    DEFAULT_READ_LIMIT_BYTES, FileEntry, FileError, FileKind, FileProvider, RootPath,
    check_upload_size,
};
use crate::grants::{FILE_DOWNLOAD_ACTION, FILE_UPLOAD_ACTION};
use crate::kind::InstanceKind;
use crate::provider::ExternalId;
use crate::registry::ProviderRegistry;

/// Opens file tunnel streams over the node's provider registry.
pub struct FileTunnelAttachment {
    registry: Arc<ProviderRegistry>,
    upload_limit_bytes: Arc<AtomicU64>,
}

impl FileTunnelAttachment {
    /// Build the attachment for `registry` with the node's live upload limit.
    #[must_use]
    pub fn new(registry: Arc<ProviderRegistry>, upload_limit_bytes: Arc<AtomicU64>) -> Self {
        Self {
            registry,
            upload_limit_bytes,
        }
    }
}

#[async_trait]
impl TunnelAttachment for FileTunnelAttachment {
    async fn open(
        &self,
        request: &TunnelRequest,
        action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError> {
        let instance = request.instance().ok_or_else(|| {
            DomainError::validation("instance", "a file stream needs an instance binding")
        })?;
        let kind: InstanceKind = instance.kind().parse()?;
        let id = ExternalId::new(instance.id());
        let provider = self.registry.for_instance(&id).await?;
        if !provider.kinds().contains(&kind) {
            return Err(DomainError::not_found("instance"));
        }
        let files = self.registry.files_for_instance(&id).await?;
        let resource = request
            .resource()
            .ok_or_else(|| DomainError::validation("path", "a file stream needs a path binding"))?;
        let path = RootPath::parse(resource).map_err(file_error_to_domain)?;
        let node_limit = self.upload_limit_bytes.load(Ordering::Relaxed);
        let chunk = limits.max_frame_bytes().max(1);

        match action {
            FILE_DOWNLOAD_ACTION => open_download(files, id, path, request.size(), chunk).await,
            FILE_UPLOAD_ACTION => open_upload(files, id, path, request.size(), node_limit, limits),
            _ => Err(DomainError::Forbidden),
        }
    }
}

async fn open_download(
    files: Arc<dyn FileProvider>,
    id: ExternalId,
    path: RootPath,
    request_size: Option<u64>,
    chunk: usize,
) -> Result<Box<dyn TunnelStream>, DomainError> {
    let max_bytes = request_size
        .filter(|size| *size > 0)
        .unwrap_or(DEFAULT_READ_LIMIT_BYTES);
    let content = files
        .read_file(&id, &path, max_bytes)
        .await
        .map_err(file_error_to_domain)?;
    Ok(Box::new(FileDownloadStream::new(content.content, chunk)))
}

fn open_upload(
    files: Arc<dyn FileProvider>,
    id: ExternalId,
    path: RootPath,
    request_size: Option<u64>,
    node_limit: u64,
    limits: &TunnelLimits,
) -> Result<Box<dyn TunnelStream>, DomainError> {
    if path.is_root() {
        return Err(DomainError::validation("path", "cannot write the root"));
    }
    let limit = check_upload_size(node_limit, request_size.unwrap_or(0), 0)
        .map_err(file_error_to_domain)?;
    let (input_tx, input_rx) = mpsc::channel(limits.max_in_flight_frames().max(1));
    Ok(Box::new(FileUploadStream::new(
        files, id, path, limit, input_tx, input_rx,
    )))
}

fn file_error_to_domain(error: FileError) -> DomainError {
    match error {
        FileError::InvalidPath(reason) => DomainError::validation("path", reason),
        FileError::InvalidPermissions(reason) => DomainError::validation("permissions", reason),
        FileError::NotFound(_) => DomainError::not_found("file"),
        FileError::AlreadyExists(reason) | FileError::NotEditable(reason) => {
            DomainError::conflict(reason)
        }
        FileError::TooLarge(reason) => DomainError::validation("file", reason),
        FileError::TransferRefused(_) => DomainError::Forbidden,
        FileError::Unsupported(operation) => DomainError::unsupported(operation),
        FileError::Provider(reason) => DomainError::unavailable(reason),
    }
}

struct FileDownloadStream {
    content: Option<Vec<u8>>,
    chunk: usize,
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
}

impl FileDownloadStream {
    fn new(content: Vec<u8>, chunk: usize) -> Self {
        let (input_tx, _input_rx) = mpsc::channel(1);
        Self {
            content: Some(content),
            chunk: chunk.max(1),
            input_tx: Some(input_tx),
        }
    }
}

#[async_trait]
impl TunnelStream for FileDownloadStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let content = self.content.take().unwrap_or_default();
        let chunk = self.chunk;
        Box::pin(futures::stream::unfold(
            (content, 0usize),
            move |(content, offset)| async move {
                if offset >= content.len() {
                    return None;
                }
                let end = (offset + chunk).min(content.len());
                let part = content[offset..end].to_vec();
                Some((part, (content, end)))
            },
        ))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input_tx.take().unwrap_or_else(|| {
            let (tx, _rx) = mpsc::channel(1);
            tx
        })
    }

    async fn close(&mut self) {
        self.content = None;
        self.input_tx = None;
    }
}

struct FileUploadStream {
    files: Arc<dyn FileProvider>,
    id: ExternalId,
    path: RootPath,
    limit: u64,
    input_tx: Option<mpsc::Sender<Vec<u8>>>,
    input_rx: Option<mpsc::Receiver<Vec<u8>>>,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
}

impl FileUploadStream {
    fn new(
        files: Arc<dyn FileProvider>,
        id: ExternalId,
        path: RootPath,
        limit: u64,
        input_tx: mpsc::Sender<Vec<u8>>,
        input_rx: mpsc::Receiver<Vec<u8>>,
    ) -> Self {
        Self {
            files,
            id,
            path,
            limit,
            input_tx: Some(input_tx),
            input_rx: Some(input_rx),
            cancel: Arc::new(Notify::new()),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[async_trait]
impl TunnelStream for FileUploadStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let Some(input) = self.input_rx.take() else {
            return Box::pin(futures::stream::empty());
        };
        let state = UploadState {
            input: Some(input),
            files: Arc::clone(&self.files),
            id: self.id.clone(),
            path: self.path.clone(),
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

struct UploadState {
    input: Option<mpsc::Receiver<Vec<u8>>>,
    files: Arc<dyn FileProvider>,
    id: ExternalId,
    path: RootPath,
    limit: u64,
    cancel: Arc<Notify>,
    cancelled: Arc<AtomicBool>,
    done: bool,
}

async fn upload_step(mut state: UploadState) -> Option<(Vec<u8>, UploadState)> {
    if state.done {
        return None;
    }
    state.done = true;

    let mut content = Vec::new();
    let cancel = Arc::clone(&state.cancel);
    loop {
        if state.cancelled.load(Ordering::SeqCst) {
            state.input = None;
            return None;
        }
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
                state.input = None;
                return None;
            }
            Some(None) => break,
            Some(Some(chunk)) => {
                let new_len = content.len().saturating_add(chunk.len());
                if u64::try_from(new_len).unwrap_or(u64::MAX) > state.limit {
                    state.input = None;
                    return Some((
                        upload_failure(
                            "too_large",
                            format!("the upload exceeds the {} byte limit", state.limit),
                        ),
                        state,
                    ));
                }
                content.extend_from_slice(&chunk);
            }
        }
    }

    let result = commit_upload(
        &state.files,
        &state.id,
        &state.path,
        &content,
        &state.cancelled,
    )
    .await;
    let frame = match result {
        Ok(entry) => upload_success(&entry),
        Err(error) => upload_error(&error),
    };
    Some((frame, state))
}

async fn commit_upload(
    files: &Arc<dyn FileProvider>,
    id: &ExternalId,
    path: &RootPath,
    content: &[u8],
    cancelled: &AtomicBool,
) -> Result<FileEntry, FileError> {
    if cancelled.load(Ordering::SeqCst) {
        return Err(FileError::Provider("the upload was cancelled".to_owned()));
    }
    let parent = path
        .parent()
        .ok_or_else(|| FileError::InvalidPath(path.as_str().to_owned()))?;
    let temp = parent.join(&format!(".leaf-upload-{}.tmp", uuid::Uuid::now_v7()))?;

    if let Err(error) = files.write_file(id, &temp, content).await {
        discard(files, id, &temp).await;
        return Err(error);
    }
    if cancelled.load(Ordering::SeqCst) {
        discard(files, id, &temp).await;
        return Err(FileError::Provider("the upload was cancelled".to_owned()));
    }

    match existing_entry(files, id, &parent, path).await {
        Ok(Some(entry)) if entry.kind != FileKind::File => {
            discard(files, id, &temp).await;
            return Err(FileError::AlreadyExists(path.as_str().to_owned()));
        }
        Ok(Some(entry)) if !entry.editable => {
            discard(files, id, &temp).await;
            return Err(FileError::NotEditable(path.as_str().to_owned()));
        }
        Ok(_) => {}
        Err(error) => {
            discard(files, id, &temp).await;
            return Err(error);
        }
    }

    match files.rename_file(id, &temp, path).await {
        Ok(entry) => Ok(entry),
        Err(FileError::AlreadyExists(_)) => {
            if let Err(error) = files.delete_files(id, std::slice::from_ref(path)).await {
                discard(files, id, &temp).await;
                return Err(error);
            }
            match files.rename_file(id, &temp, path).await {
                Ok(entry) => Ok(entry),
                Err(error) => {
                    discard(files, id, &temp).await;
                    Err(error)
                }
            }
        }
        Err(error) => {
            discard(files, id, &temp).await;
            Err(error)
        }
    }
}

async fn existing_entry(
    files: &Arc<dyn FileProvider>,
    id: &ExternalId,
    parent: &RootPath,
    path: &RootPath,
) -> Result<Option<FileEntry>, FileError> {
    let entries = files.list_files(id, parent).await?;
    Ok(entries
        .into_iter()
        .find(|entry| entry.path == path.as_str()))
}

async fn discard(files: &Arc<dyn FileProvider>, id: &ExternalId, path: &RootPath) {
    let _ = files.delete_files(id, std::slice::from_ref(path)).await;
}

fn upload_success(entry: &FileEntry) -> Vec<u8> {
    let kind = match entry.kind {
        FileKind::File => "file",
        FileKind::Directory => "directory",
        FileKind::Symlink => "symlink",
    };
    serde_json::to_vec(&serde_json::json!({
        "ok": true,
        "entry": {
            "path": entry.path,
            "name": entry.name,
            "kind": kind,
            "size_bytes": entry.size_bytes,
            "permissions": entry.permissions,
            "modified_at_unix_ms": entry.modified_at_unix_ms,
            "editable": entry.editable,
        }
    }))
    .unwrap_or_default()
}

fn upload_error(error: &FileError) -> Vec<u8> {
    let (code, message) = match error {
        FileError::TooLarge(reason) => ("too_large", reason.clone()),
        FileError::NotFound(reason) => ("file_not_found", reason.clone()),
        FileError::InvalidPath(reason) => ("invalid_path", reason.clone()),
        FileError::AlreadyExists(reason) | FileError::NotEditable(reason) => {
            ("conflict", reason.clone())
        }
        FileError::TransferRefused(reason) => ("file_forbidden", reason.clone()),
        FileError::Unsupported(operation) => ("unsupported", (*operation).to_owned()),
        FileError::InvalidPermissions(reason) | FileError::Provider(reason) => {
            ("file_error", reason.clone())
        }
    };
    upload_failure(code, message)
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use ed25519_dalek::SigningKey;
    use jiff::Timestamp;
    use leaf_kernel::clock::FixedClock;
    use leaf_kernel::grants::{GrantClaims, GrantInstance, GrantPublicKey};

    use super::*;
    use crate::files::FileProvider;
    use crate::grants::{NODE_GRANT_AUDIENCE, NodeGrantAuthority};
    use crate::mock::MockProvider;
    use crate::provider::{InstanceProvider, RecordingSink, spec};
    use crate::tunnel::{
        ManualTimers, TunnelCloseReason, TunnelError, TunnelKind, TunnelLimits, TunnelManager,
        TunnelOutput,
    };

    const NODE: &str = "node-1";

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid timestamp")
    }

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn public_key(key: &SigningKey) -> GrantPublicKey {
        GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
    }

    struct Fixture {
        provider: Arc<MockProvider>,
        files: Arc<dyn FileProvider>,
        id: ExternalId,
        instance: GrantInstance,
        key: SigningKey,
        upload_limit: Arc<AtomicU64>,
        limits: TunnelLimits,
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
        let files: Arc<dyn FileProvider> = Arc::clone(&provider) as Arc<dyn FileProvider>;
        Fixture {
            provider,
            files,
            id: id.clone(),
            instance: GrantInstance::new("container", id.as_str()).expect("valid instance"),
            key: signing_key(),
            upload_limit: Arc::new(AtomicU64::new(1_024)),
            limits: TunnelLimits::default(),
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

        fn manager(&self) -> TunnelManager {
            TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
                .with_authority(Arc::new(
                    NodeGrantAuthority::for_node(public_key(&self.key), NODE)
                        .expect("a valid authority"),
                ))
                .with_attachment(
                    TunnelKind::File,
                    Arc::new(FileTunnelAttachment::new(
                        self.registry(),
                        Arc::clone(&self.upload_limit),
                    )),
                )
                .with_limits(self.limits)
        }

        fn token(&self, action: &str, path: &str, max_size: u64) -> String {
            GrantClaims::new(NODE_GRANT_AUDIENCE, NODE, action, 1_000, 1_600)
                .expect("valid claims")
                .with_instance(self.instance.clone())
                .with_resource(path)
                .expect("a resource")
                .with_max_size(max_size)
                .single_use()
                .sign(&self.key)
                .expect("signs")
        }

        fn request(&self, stream_id: u32, token: &str, path: &str, size: u64) -> TunnelRequest {
            TunnelRequest::new(stream_id, TunnelKind::File, token)
                .expect("a valid request")
                .with_instance(self.instance.clone())
                .with_resource(path)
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

    fn status(frame: &[u8]) -> serde_json::Value {
        serde_json::from_slice(frame).expect("a status frame")
    }

    #[tokio::test]
    async fn file_download_streams_bounded_chunks_and_cancels() {
        let fixture = fixture().await;
        let path = RootPath::parse("/big.bin").expect("a valid path");
        fixture
            .files
            .write_file(&fixture.id, &path, b"abcdefghij")
            .await
            .expect("writes the file");
        let limits = fixture
            .limits
            .with_max_frame_bytes(4)
            .expect("a valid frame bound")
            .with_max_in_flight_frames(1)
            .expect("a valid queue bound");
        let manager = fixture.manager().with_limits(limits);
        let token = fixture.token(FILE_DOWNLOAD_ACTION, "/big.bin", 1_024);
        let mut handle = manager
            .open(fixture.request(1, &token, "/big.bin", 1_024), at(1_100))
            .await
            .expect("opens the download");
        assert_eq!(next_data(&mut handle).await, b"abcd");
        assert_eq!(next_data(&mut handle).await, b"efgh");
        assert_eq!(next_data(&mut handle).await, b"ij");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);

        let token = fixture.token(FILE_DOWNLOAD_ACTION, "/big.bin", 1_024);
        let mut handle = manager
            .open(fixture.request(2, &token, "/big.bin", 1_024), at(1_100))
            .await
            .expect("opens another download");
        manager.cancel(2).expect("cancels the stream");
        let reason = loop {
            match handle.next_output().await {
                Some(TunnelOutput::Data(_)) => {}
                Some(TunnelOutput::Closed(reason)) => break reason,
                None => panic!("the stream ended without a close reason"),
            }
        };
        assert_eq!(reason, TunnelCloseReason::Cancelled);
        let audit = manager.closed_event(2).await.expect("audited");
        assert_eq!(audit.reason, TunnelCloseReason::Cancelled);
    }

    #[tokio::test]
    async fn file_upload_streams_chunks_and_commits_atomically() {
        let fixture = fixture().await;
        let directory = RootPath::parse("/dir").expect("a valid path");
        fixture
            .files
            .create_directory(&fixture.id, &directory)
            .await
            .expect("creates the directory");
        let manager = fixture.manager();
        let token = fixture.token(FILE_UPLOAD_ACTION, "/dir/out.txt", 1_024);
        let mut handle = manager
            .open(fixture.request(3, &token, "/dir/out.txt", 1_024), at(1_100))
            .await
            .expect("opens the upload");
        manager.send_input(3, b"hello").expect("first chunk");
        let path = RootPath::parse("/dir/out.txt").expect("a valid path");
        assert!(
            fixture
                .files
                .read_file(&fixture.id, &path, 1_024)
                .await
                .is_err(),
            "the final file is not visible before the input ends"
        );
        manager.send_input(3, b" world").expect("second chunk");
        manager.finish_input(3).expect("ends the input");
        let frame = next_data(&mut handle).await;
        let status = status(&frame);
        assert_eq!(status["ok"], true);
        assert_eq!(status["entry"]["path"], "/dir/out.txt");
        assert_eq!(status["entry"]["size_bytes"], 11);
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);
        let content = fixture
            .files
            .read_file(&fixture.id, &path, 1_024)
            .await
            .expect("reads the committed file");
        assert_eq!(content.content, b"hello world");
        let listed = fixture
            .files
            .list_files(&fixture.id, &directory)
            .await
            .expect("lists the directory");
        assert!(
            listed.iter().all(|entry| entry.name == "out.txt"),
            "no temp file is left behind: {listed:?}"
        );
    }

    #[tokio::test]
    async fn file_upload_over_limit_is_refused_mid_stream_without_commit() {
        let fixture = fixture().await;
        fixture.upload_limit.store(8, Ordering::SeqCst);
        let manager = fixture.manager();
        let token = fixture.token(FILE_UPLOAD_ACTION, "/big.txt", 100);
        let mut handle = manager
            .open(fixture.request(4, &token, "/big.txt", 100), at(1_100))
            .await
            .expect("opens the upload");
        manager.send_input(4, b"12345").expect("first chunk");
        manager.send_input(4, b"67890").expect("second chunk");
        let frame = next_data(&mut handle).await;
        let status = status(&frame);
        assert_eq!(status["ok"], false);
        assert_eq!(status["code"], "too_large");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Completed);
        let path = RootPath::parse("/big.txt").expect("a valid path");
        assert!(
            fixture
                .files
                .read_file(&fixture.id, &path, 1_024)
                .await
                .is_err(),
            "an oversized upload stores nothing"
        );
        let listed = fixture
            .files
            .list_files(&fixture.id, &RootPath::root())
            .await
            .expect("lists the root");
        assert!(listed.is_empty(), "no temp file is left: {listed:?}");
    }

    #[tokio::test]
    async fn file_upload_cancel_discards_partial_data() {
        let fixture = fixture().await;
        let manager = fixture.manager();
        let token = fixture.token(FILE_UPLOAD_ACTION, "/partial.txt", 1_024);
        let mut handle = manager
            .open(fixture.request(5, &token, "/partial.txt", 1_024), at(1_100))
            .await
            .expect("opens the upload");
        manager.send_input(5, b"partial").expect("a chunk");
        manager.cancel(5).expect("cancels the upload");
        assert_eq!(next_closed(&mut handle).await, TunnelCloseReason::Cancelled);
        let path = RootPath::parse("/partial.txt").expect("a valid path");
        assert!(
            fixture
                .files
                .read_file(&fixture.id, &path, 1_024)
                .await
                .is_err(),
            "a cancelled upload commits nothing"
        );
    }

    #[tokio::test]
    async fn file_path_traversal_is_rejected_at_the_node() {
        let fixture = fixture().await;
        let manager = fixture.manager();
        let token = fixture.token(FILE_DOWNLOAD_ACTION, "/../secret", 1_024);
        let error = manager
            .open(fixture.request(6, &token, "/../secret", 1_024), at(1_100))
            .await
            .expect_err("traversal is refused");
        assert!(
            matches!(
                error,
                TunnelError::FileRejected {
                    code: "invalid_path",
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(manager.active_streams(), Vec::<u32>::new());
    }

    #[tokio::test]
    async fn file_stream_byte_cap_closes_with_limit_exceeded() {
        let fixture = fixture().await;
        let path = RootPath::parse("/cap.bin").expect("a valid path");
        fixture
            .files
            .write_file(&fixture.id, &path, b"0123456789")
            .await
            .expect("writes the file");
        let limits = fixture
            .limits
            .with_max_frame_bytes(4)
            .expect("valid frame bound")
            .with_max_stream_bytes(4)
            .expect("valid stream bound");
        let manager = fixture.manager().with_limits(limits);
        let token = fixture.token(FILE_DOWNLOAD_ACTION, "/cap.bin", 1_024);
        let mut handle = manager
            .open(fixture.request(7, &token, "/cap.bin", 1_024), at(1_100))
            .await
            .expect("opens the download");
        assert_eq!(next_data(&mut handle).await, b"0123");
        assert_eq!(
            next_closed(&mut handle).await,
            TunnelCloseReason::LimitExceeded
        );
        let audit = manager.closed_event(7).await.expect("audited");
        assert_eq!(audit.reason, TunnelCloseReason::LimitExceeded);
    }

    #[tokio::test]
    async fn file_upload_idle_timeout_discards_the_partial_upload() {
        let fixture = fixture().await;
        let limits = fixture
            .limits
            .with_idle_timeout(Duration::from_secs(10))
            .expect("valid idle bound")
            .with_absolute_timeout(Duration::from_secs(3_600))
            .expect("valid absolute bound");
        let clock = FixedClock::new(at(1_100));
        let timers = Arc::new(ManualTimers::new(Arc::new(clock.clone())));
        let manager = TunnelManager::new(Arc::new(clock.clone()))
            .with_authority(Arc::new(
                NodeGrantAuthority::for_node(public_key(&fixture.key), NODE)
                    .expect("a valid authority"),
            ))
            .with_attachment(
                TunnelKind::File,
                Arc::new(FileTunnelAttachment::new(
                    fixture.registry(),
                    Arc::clone(&fixture.upload_limit),
                )),
            )
            .with_limits(limits)
            .with_timers(timers.clone());
        let token = fixture.token(FILE_UPLOAD_ACTION, "/idle.txt", 1_024);
        let mut handle = manager
            .open(fixture.request(8, &token, "/idle.txt", 1_024), at(1_100))
            .await
            .expect("opens the upload");
        manager.send_input(8, b"partial").expect("a chunk");
        tokio::task::yield_now().await;
        clock.advance(11);
        timers.wake();
        assert_eq!(
            next_closed(&mut handle).await,
            TunnelCloseReason::IdleTimeout
        );
        let path = RootPath::parse("/idle.txt").expect("a valid path");
        assert!(
            fixture
                .files
                .read_file(&fixture.id, &path, 1_024)
                .await
                .is_err(),
            "an idle upload commits nothing"
        );
    }
}
