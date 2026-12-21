//! Test doubles shared by the backup service integration tests.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use app_backups::{BackupTunnel, BackupTunnelRequest, BackupTunnelStream};
use async_trait::async_trait;
use domain_nodes::fakes::FakeNodeGateway;
use domain_nodes::gateway::NodeResourceGateway as _;
use leaf_kernel::error::DomainError;
use sha2::Digest as _;

/// A backup tunnel fake that serves downloads from the fake node gateway and
/// records uploads, cancellations, and streamed chunks.
pub struct RecordingBackupTunnel {
    gateway: Arc<FakeNodeGateway>,
    downloads: Mutex<Vec<BackupTunnelRequest>>,
    uploads: Mutex<Vec<BackupTunnelRequest>>,
    cancelled: Arc<AtomicUsize>,
    uploaded: Arc<Mutex<Vec<Vec<u8>>>>,
    reject_reason: Mutex<Option<String>>,
    fail_send_after: Mutex<Option<usize>>,
    sent: Arc<AtomicUsize>,
}

impl RecordingBackupTunnel {
    /// Build the fake over the fake node gateway that owns the archives.
    #[must_use]
    pub fn new(gateway: Arc<FakeNodeGateway>) -> Self {
        Self {
            gateway,
            downloads: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
            cancelled: Arc::new(AtomicUsize::new(0)),
            uploaded: Arc::new(Mutex::new(Vec::new())),
            reject_reason: Mutex::new(None),
            fail_send_after: Mutex::new(None),
            sent: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// The download requests opened so far.
    pub fn downloads(&self) -> Vec<BackupTunnelRequest> {
        self.downloads.lock().expect("no test panics").clone()
    }

    /// The upload requests opened so far.
    pub fn uploads(&self) -> Vec<BackupTunnelRequest> {
        self.uploads.lock().expect("no test panics").clone()
    }

    /// How many streams were cancelled.
    pub fn cancelled(&self) -> usize {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// The archives the fake node committed.
    pub fn uploaded(&self) -> Vec<Vec<u8>> {
        self.uploaded.lock().expect("no test panics").clone()
    }

    /// Make uploads report a node-side rejection after the stream ends.
    pub fn reject_uploads(&self, reason: &str) {
        *self.reject_reason.lock().expect("no test panics") = Some(reason.to_owned());
    }

    /// Make uploads fail sending after `chunks` chunks.
    pub fn fail_send_after(&self, chunks: usize) {
        *self.fail_send_after.lock().expect("no test panics") = Some(chunks);
    }
}

#[async_trait]
impl BackupTunnel for RecordingBackupTunnel {
    async fn open_download(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError> {
        self.downloads
            .lock()
            .expect("no test panics")
            .push(request.clone());
        let bytes = self
            .gateway
            .download_backup(
                request.node_id(),
                request.instance(),
                &request.backup_id().to_string(),
                request.store(),
            )
            .await?;
        let chunks = bytes
            .chunks(app_backups::BACKUP_FRAME_BYTES)
            .map(<[u8]>::to_vec)
            .collect();
        Ok(Box::new(RecordingBackupStream {
            cancelled: Arc::clone(&self.cancelled),
            output: chunks,
            status: None,
            upload: None,
            uploaded: None,
            reject_reason: None,
            fail_send_after: None,
            sent: Arc::clone(&self.sent),
        }))
    }

    async fn open_upload(
        &self,
        request: BackupTunnelRequest,
    ) -> Result<Box<dyn BackupTunnelStream>, DomainError> {
        self.uploads
            .lock()
            .expect("no test panics")
            .push(request.clone());
        Ok(Box::new(RecordingBackupStream {
            cancelled: Arc::clone(&self.cancelled),
            output: VecDeque::new(),
            status: None,
            upload: Some(UploadState {
                request,
                content: Vec::new(),
                finished: false,
            }),
            uploaded: Some(Arc::clone(&self.uploaded)),
            reject_reason: self.reject_reason.lock().expect("no test panics").clone(),
            fail_send_after: *self.fail_send_after.lock().expect("no test panics"),
            sent: Arc::clone(&self.sent),
        }))
    }
}

struct UploadState {
    request: BackupTunnelRequest,
    content: Vec<u8>,
    finished: bool,
}

struct RecordingBackupStream {
    cancelled: Arc<AtomicUsize>,
    output: VecDeque<Vec<u8>>,
    status: Option<Vec<u8>>,
    upload: Option<UploadState>,
    uploaded: Option<Arc<Mutex<Vec<Vec<u8>>>>>,
    reject_reason: Option<String>,
    fail_send_after: Option<usize>,
    sent: Arc<AtomicUsize>,
}

#[async_trait]
impl BackupTunnelStream for RecordingBackupStream {
    async fn recv_chunk(&mut self) -> Result<Option<Vec<u8>>, DomainError> {
        if let Some(chunk) = self.output.pop_front() {
            return Ok(Some(chunk));
        }
        Ok(self.status.take())
    }

    async fn send_chunk(&mut self, chunk: Vec<u8>) -> Result<(), DomainError> {
        let Some(upload) = self.upload.as_mut() else {
            return Err(DomainError::unavailable("not an upload stream"));
        };
        if upload.finished {
            return Err(DomainError::unavailable("the upload already ended"));
        }
        let sent = self.sent.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_send_after.is_some_and(|limit| sent > limit) {
            return Err(DomainError::unavailable("the node closed the upload"));
        }
        upload.content.extend_from_slice(&chunk);
        Ok(())
    }

    async fn finish_input(&mut self) -> Result<(), DomainError> {
        let Some(upload) = self.upload.as_mut() else {
            return Err(DomainError::unavailable("not an upload stream"));
        };
        upload.finished = true;
        if let Some(reason) = self.reject_reason.clone() {
            self.status = Some(
                serde_json::json!({
                    "ok": false,
                    "code": "rejected",
                    "message": reason,
                })
                .to_string()
                .into_bytes(),
            );
            return Ok(());
        }
        let mut hasher = sha2::Sha256::new();
        hasher.update(&upload.content);
        let mut checksum = String::with_capacity(64);
        for byte in hasher.finalize() {
            let _ = write!(checksum, "{byte:02x}");
        }
        let expected = upload.request.checksum().unwrap_or_default();
        if checksum.eq_ignore_ascii_case(expected) {
            if let Some(uploaded) = self.uploaded.as_ref() {
                uploaded
                    .lock()
                    .expect("no test panics")
                    .push(upload.content.clone());
            }
            self.status = Some(
                serde_json::json!({
                    "ok": true,
                    "backup_id": upload.request.backup_id().to_string(),
                    "checksum": checksum,
                    "size_bytes": upload.content.len(),
                })
                .to_string()
                .into_bytes(),
            );
        } else {
            self.status = Some(
                serde_json::json!({
                    "ok": false,
                    "code": "checksum_mismatch",
                    "message": "the archive checksum does not match",
                })
                .to_string()
                .into_bytes(),
            );
        }
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}
