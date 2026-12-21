//! The node-side tunnel manager: capability verification, bounded streams,
//! timeouts, cancellation, revocation, and audit records.

use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::{Stream, StreamExt};
use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance};
use tokio::sync::{Notify, mpsc};

use super::timers::{SystemTimers, TunnelTimers, add_timeout};
use super::{TunnelAttachments, TunnelLimits, TunnelRequest, TunnelStream};
use crate::grants::{
    BACKUP_DOWNLOAD_ACTION, BACKUP_UPLOAD_ACTION, FILE_DOWNLOAD_ACTION, FILE_UPLOAD_ACTION,
    NodeGrantAuthority, TRANSFER_EXPORT_ACTION, TRANSFER_IMPORT_ACTION,
};
use crate::tunnel::TunnelKind;

fn action_allowed(kind: TunnelKind, action: &str) -> bool {
    match kind {
        TunnelKind::File => action == FILE_DOWNLOAD_ACTION || action == FILE_UPLOAD_ACTION,
        TunnelKind::Backup => action == BACKUP_DOWNLOAD_ACTION || action == BACKUP_UPLOAD_ACTION,
        TunnelKind::Transfer => {
            action == TRANSFER_EXPORT_ACTION || action == TRANSFER_IMPORT_ACTION
        }
        _ => action == kind.action(),
    }
}

/// Why the node refused or closed a tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TunnelError {
    /// The capability was missing, malformed, expired, replayed, or bound to
    /// another node, audience, instance, resource, or size.
    #[error("tunnel capability is not authorized")]
    Unauthorized,
    /// The capability authorizes another stream kind.
    #[error("tunnel capability authorizes another stream kind")]
    WrongKind,
    /// The stream exceeded a frame, byte, rate, or backpressure limit.
    #[error("tunnel limit exceeded: {0}")]
    LimitExceeded(String),
    /// No active stream has this id.
    #[error("tunnel stream {0} is unknown")]
    UnknownStream(u32),
    /// The stream is already closed.
    #[error("tunnel stream is closed")]
    Closed,
    /// The stream closed because it went idle or outlived its absolute limit.
    #[error("tunnel stream timed out")]
    TimedOut,
    /// No local attachment serves this kind.
    #[error("tunnel attachment is unavailable: {0}")]
    AttachmentUnavailable(String),
    /// A file attachment refused the operation with a stable wire code.
    #[error("{message}")]
    FileRejected {
        /// The stable wire code the panel maps to a file error.
        code: &'static str,
        /// The human-readable reason.
        message: String,
    },
}

impl TunnelError {
    /// The stable wire code a `TunnelRejected` or `Error` carries.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::WrongKind => "wrong_kind",
            Self::LimitExceeded(_) => "limit_exceeded",
            Self::UnknownStream(_) => "unknown_stream",
            Self::Closed => "closed",
            Self::TimedOut => "timed_out",
            Self::AttachmentUnavailable(_) => "attachment_unavailable",
            Self::FileRejected { code, .. } => code,
        }
    }
}

/// Why a tunnel stream closed, recorded in the audit event and sent to the
/// panel when the node closed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelCloseReason {
    /// The panel sent `TunnelClose`.
    PanelClosed,
    /// The local attachment ended its output normally.
    Completed,
    /// The panel revoked the capability or the instance.
    Revoked,
    /// No frame moved in either direction within the idle timeout.
    IdleTimeout,
    /// The stream outlived its absolute timeout.
    AbsoluteTimeout,
    /// A frame, byte, rate, or open-stream limit closed the stream.
    LimitExceeded,
    /// The local consumer stopped draining its bounded input channel.
    SlowConsumer,
    /// The panel cancelled the stream or the connection went away.
    Cancelled,
}

impl TunnelCloseReason {
    /// The stable wire code a server-initiated `TunnelClose` carries.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PanelClosed => "panel_closed",
            Self::Completed => "completed",
            Self::Revoked => "revoked",
            Self::IdleTimeout => "idle_timeout",
            Self::AbsoluteTimeout => "absolute_timeout",
            Self::LimitExceeded => "limit_exceeded",
            Self::SlowConsumer => "slow_consumer",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether the node closed the stream itself and should tell the panel
    /// with a `TunnelClose` reason.
    #[must_use]
    pub fn is_server_initiated(&self) -> bool {
        matches!(
            self,
            Self::Revoked
                | Self::IdleTimeout
                | Self::AbsoluteTimeout
                | Self::LimitExceeded
                | Self::SlowConsumer
        )
    }
}

/// One item the stream produces for the owning connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelOutput {
    /// A bounded chunk of tunnel bytes, already split to the frame limit.
    Data(Vec<u8>),
    /// The stream ended; no more output follows.
    Closed(TunnelCloseReason),
}

/// The record of one tunnel stream, written when it closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelAuditEvent {
    /// The panel-chosen stream id.
    pub stream_id: u32,
    /// The stream kind.
    pub kind: TunnelKind,
    /// The grant id of the capability that opened the stream.
    pub capability_id: String,
    /// When the stream opened, from the manager clock.
    pub opened_at: Timestamp,
    /// When the stream closed, from the manager clock.
    pub closed_at: Option<Timestamp>,
    /// Why the stream closed.
    pub reason: TunnelCloseReason,
    /// Bytes accepted from the panel.
    pub bytes_in: u64,
    /// Bytes produced for the panel.
    pub bytes_out: u64,
}

struct StreamShared {
    stream_id: u32,
    kind: TunnelKind,
    capability_id: String,
    instance: Option<GrantInstance>,
    limits: TunnelLimits,
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    activity: Notify,
    close: Mutex<Option<TunnelCloseReason>>,
    close_notify: Notify,
}

impl StreamShared {
    fn close_requested(&self) -> Option<TunnelCloseReason> {
        *lock(&self.close)
    }

    fn request_close(&self, reason: TunnelCloseReason) {
        let mut guard = lock(&self.close);
        if guard.is_none() {
            *guard = Some(reason);
            drop(guard);
            self.close_notify.notify_one();
        }
    }

    fn send_input(&self, data: &[u8]) -> Result<(), TunnelError> {
        if let Some(reason) = self.close_requested() {
            return Err(match reason {
                TunnelCloseReason::IdleTimeout | TunnelCloseReason::AbsoluteTimeout => {
                    TunnelError::TimedOut
                }
                _ => TunnelError::Closed,
            });
        }
        if data.is_empty() {
            return Ok(());
        }
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        if self.bytes_in.load(Ordering::Relaxed).saturating_add(len)
            > self.limits.max_stream_bytes()
        {
            self.request_close(TunnelCloseReason::LimitExceeded);
            return Err(TunnelError::LimitExceeded("stream bytes".to_owned()));
        }
        let sender = if let Some(sender) = lock(&self.input).as_ref() {
            sender.clone()
        } else {
            self.request_close(TunnelCloseReason::Cancelled);
            return Err(TunnelError::Closed);
        };
        for part in data.chunks(self.limits.max_frame_bytes()) {
            match sender.try_send(part.to_vec()) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    self.request_close(TunnelCloseReason::SlowConsumer);
                    return Err(TunnelError::LimitExceeded("slow consumer".to_owned()));
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    self.request_close(TunnelCloseReason::Cancelled);
                    return Err(TunnelError::Closed);
                }
            }
        }
        self.bytes_in.fetch_add(len, Ordering::Relaxed);
        self.activity.notify_one();
        Ok(())
    }

    fn finish_input(&self) -> Result<(), TunnelError> {
        if let Some(reason) = self.close_requested() {
            return Err(match reason {
                TunnelCloseReason::IdleTimeout | TunnelCloseReason::AbsoluteTimeout => {
                    TunnelError::TimedOut
                }
                _ => TunnelError::Closed,
            });
        }
        let sender = lock(&self.input).take();
        drop(sender);
        self.activity.notify_one();
        Ok(())
    }
}

fn map_attachment_error(kind: TunnelKind, error: DomainError) -> TunnelError {
    if kind != TunnelKind::File {
        return match error {
            DomainError::Forbidden => TunnelError::Unauthorized,
            other => TunnelError::AttachmentUnavailable(other.to_string()),
        };
    }
    match error {
        DomainError::Forbidden => TunnelError::Unauthorized,
        DomainError::NotFound { .. } => TunnelError::FileRejected {
            code: "file_not_found",
            message: error.to_string(),
        },
        DomainError::Validation { field, .. } => {
            let code = match field {
                "path" => "invalid_path",
                "file" => "too_large",
                _ => "invalid_file_request",
            };
            TunnelError::FileRejected {
                code,
                message: error.to_string(),
            }
        }
        DomainError::Conflict(_) => TunnelError::FileRejected {
            code: "conflict",
            message: error.to_string(),
        },
        other => TunnelError::AttachmentUnavailable(other.to_string()),
    }
}

/// One active tunnel stream the connection drains and the manager closes.
pub struct TunnelHandle {
    stream_id: u32,
    kind: TunnelKind,
    shared: Arc<StreamShared>,
    output: mpsc::Receiver<TunnelOutput>,
}

impl std::fmt::Debug for TunnelHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TunnelHandle")
            .field("stream_id", &self.stream_id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl TunnelHandle {
    /// The panel-chosen stream id.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The stream kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The next output item, or `None` once the stream ended and the channel
    /// closed.
    pub async fn next_output(&mut self) -> Option<TunnelOutput> {
        self.output.recv().await
    }

    /// The next output item if one is already queued.
    #[must_use]
    pub fn try_next_output(&mut self) -> Option<TunnelOutput> {
        self.output.try_recv().ok()
    }
}

impl Drop for TunnelHandle {
    fn drop(&mut self) {
        if self.shared.close_requested().is_none() {
            self.shared.request_close(TunnelCloseReason::Cancelled);
        }
    }
}

/// The node-side tunnel manager for one connection.
///
/// A manager verifies every capability with the node's
/// [`NodeGrantAuthority`], enforces the configured [`TunnelLimits`], pumps
/// each attachment through bounded channels, and records one
/// [`TunnelAuditEvent`] per closed stream. `connection()` derives a manager
/// with fresh stream and rate state for one envelope connection; the audit
/// log and used capabilities are shared with the template.
pub struct TunnelManager {
    authority: Option<Arc<NodeGrantAuthority>>,
    attachments: Arc<TunnelAttachments>,
    limits: TunnelLimits,
    clock: Arc<dyn Clock>,
    timers: Arc<dyn TunnelTimers>,
    audit: Arc<Mutex<Vec<TunnelAuditEvent>>>,
    audit_notify: Arc<Notify>,
    streams: Arc<Mutex<HashMap<u32, Arc<StreamShared>>>>,
    opened: Arc<Mutex<VecDeque<Timestamp>>>,
    used_capabilities: Arc<Mutex<HashMap<String, i64>>>,
}

impl TunnelManager {
    /// Build a manager with no grant authority, so every open is refused until
    /// one is configured with [`with_authority`](Self::with_authority).
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        let timers = Arc::new(SystemTimers::new(Arc::clone(&clock)));
        Self {
            authority: None,
            attachments: Arc::new(TunnelAttachments::new()),
            limits: TunnelLimits::default(),
            clock,
            timers,
            audit: Arc::new(Mutex::new(Vec::new())),
            audit_notify: Arc::new(Notify::new()),
            streams: Arc::new(Mutex::new(HashMap::new())),
            opened: Arc::new(Mutex::new(VecDeque::new())),
            used_capabilities: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Verify capabilities with `authority`.
    #[must_use]
    pub fn with_authority(mut self, authority: Arc<NodeGrantAuthority>) -> Self {
        self.authority = Some(authority);
        self
    }

    /// Open local attachments from `attachments`.
    #[must_use]
    pub fn with_attachments(mut self, attachments: TunnelAttachments) -> Self {
        self.attachments = Arc::new(attachments);
        self
    }

    /// Register `attachment` for `kind`, keeping the existing attachments.
    #[must_use]
    pub fn with_attachment(
        mut self,
        kind: TunnelKind,
        attachment: Arc<dyn super::TunnelAttachment>,
    ) -> Self {
        self.attachments = Arc::new(self.attachments.with_entry(kind, attachment));
        self
    }

    /// Apply `limits` to every stream this manager opens.
    #[must_use]
    pub fn with_limits(mut self, limits: TunnelLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Record audit timestamps with `clock` and use wall-clock tunnel timers.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.timers = Arc::new(SystemTimers::new(Arc::clone(&clock)));
        self.clock = clock;
        self
    }

    /// Wait for idle and absolute deadlines with `timers`.
    #[must_use]
    pub fn with_timers(mut self, timers: Arc<dyn TunnelTimers>) -> Self {
        self.timers = timers;
        self
    }

    /// Derive a manager for one connection: fresh streams and open rate, the
    /// same authority, attachments, limits, clock, audit log, and used
    /// capabilities.
    #[must_use]
    pub fn connection(&self) -> Self {
        Self {
            authority: self.authority.clone(),
            attachments: Arc::clone(&self.attachments),
            limits: self.limits,
            clock: Arc::clone(&self.clock),
            timers: Arc::clone(&self.timers),
            audit: Arc::clone(&self.audit),
            audit_notify: Arc::clone(&self.audit_notify),
            streams: Arc::new(Mutex::new(HashMap::new())),
            opened: Arc::new(Mutex::new(VecDeque::new())),
            used_capabilities: Arc::clone(&self.used_capabilities),
        }
    }

    /// The current time from the manager clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// Verify `request`'s capability, enforce the open limits, and open its
    /// local attachment.
    ///
    /// # Errors
    ///
    /// Returns [`TunnelError::Unauthorized`] or [`TunnelError::WrongKind`] when
    /// the capability does not authorize this stream, [`TunnelError::LimitExceeded`]
    /// when an open limit is reached, and
    /// [`TunnelError::AttachmentUnavailable`] when no local provider attaches.
    pub async fn open(
        &self,
        request: TunnelRequest,
        now: Timestamp,
    ) -> Result<TunnelHandle, TunnelError> {
        let authority = self.authority.as_ref().ok_or(TunnelError::Unauthorized)?;
        let action = authority
            .action_of(request.capability_token())
            .map_err(|_| TunnelError::Unauthorized)?;
        if !action_allowed(request.kind(), &action) {
            return Err(TunnelError::WrongKind);
        }
        let claims = authority
            .authorize_operation(
                request.capability_token(),
                &action,
                request.instance().cloned(),
                request.resource(),
                request.size(),
                now,
            )
            .map_err(|_| TunnelError::Unauthorized)?;
        let capability_id = claims.id().to_string();
        self.consume_capability(&claims, now)?;
        self.check_open_rate(now)?;
        self.check_open_streams()?;

        let limits = self.limits;
        let mut stream = self
            .attachments
            .attachment(request.kind())
            .open(&request, &action, &limits)
            .await
            .map_err(|error| map_attachment_error(request.kind(), error))?;

        let reservation = {
            let mut streams = lock(&self.streams);
            if streams.len() >= limits.max_open_streams() {
                Err("open streams".to_owned())
            } else {
                match streams.entry(request.stream_id()) {
                    std::collections::hash_map::Entry::Occupied(_) => {
                        Err("stream id is already open".to_owned())
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let output = stream.take_output();
                        let input = stream.take_input();
                        let (outbound, outbound_rx) = mpsc::channel(limits.max_in_flight_frames());
                        let shared = Arc::new(StreamShared {
                            stream_id: request.stream_id(),
                            kind: request.kind(),
                            capability_id,
                            instance: request.instance().cloned(),
                            limits,
                            input: Mutex::new(Some(input)),
                            bytes_in: AtomicU64::new(0),
                            bytes_out: AtomicU64::new(0),
                            activity: Notify::new(),
                            close: Mutex::new(None),
                            close_notify: Notify::new(),
                        });
                        entry.insert(Arc::clone(&shared));
                        Ok((output, outbound, outbound_rx, shared))
                    }
                }
            }
        };
        let (output, outbound, outbound_rx, shared) = match reservation {
            Ok(parts) => parts,
            Err(reason) => {
                stream.close().await;
                return Err(TunnelError::LimitExceeded(reason));
            }
        };

        let task = StreamTask {
            shared: Arc::clone(&shared),
            outbound,
            streams: Arc::clone(&self.streams),
            audit: Arc::clone(&self.audit),
            audit_notify: Arc::clone(&self.audit_notify),
            clock: Arc::clone(&self.clock),
            timers: Arc::clone(&self.timers),
            opened_at: now,
        };
        tokio::spawn(task.run(stream, output));

        Ok(TunnelHandle {
            stream_id: request.stream_id(),
            kind: request.kind(),
            shared,
            output: outbound_rx,
        })
    }

    /// Route one bounded chunk from the panel to the stream's attachment.
    ///
    /// # Errors
    ///
    /// Returns [`TunnelError::UnknownStream`] for an id that is not active,
    /// [`TunnelError::LimitExceeded`] when the stream byte cap or the bounded
    /// input queue is exhausted, and [`TunnelError::Closed`] or
    /// [`TunnelError::TimedOut`] when the stream already ended.
    pub fn send_input(&self, stream_id: u32, data: &[u8]) -> Result<(), TunnelError> {
        self.stream(stream_id)?.send_input(data)
    }

    /// Signal that the panel sent the end of a stream's input, so an upload
    /// attachment can finish and commit its temp file.
    ///
    /// # Errors
    ///
    /// Returns [`TunnelError::UnknownStream`] for an id that is not active and
    /// [`TunnelError::Closed`] or [`TunnelError::TimedOut`] when the stream
    /// already ended.
    pub fn finish_input(&self, stream_id: u32) -> Result<(), TunnelError> {
        self.stream(stream_id)?.finish_input()
    }

    /// Close an active stream because the panel asked to.
    ///
    /// # Errors
    ///
    /// Returns [`TunnelError::UnknownStream`] when no active stream has the id.
    pub fn close(&self, stream_id: u32) -> Result<(), TunnelError> {
        self.stream(stream_id)?
            .request_close(TunnelCloseReason::PanelClosed);
        Ok(())
    }

    /// Cancel an active stream and release its attachment.
    ///
    /// # Errors
    ///
    /// Returns [`TunnelError::UnknownStream`] when no active stream has the id.
    pub fn cancel(&self, stream_id: u32) -> Result<(), TunnelError> {
        self.stream(stream_id)?
            .request_close(TunnelCloseReason::Cancelled);
        Ok(())
    }

    /// Close every active stream opened by `capability_id`; returns how many
    /// streams were asked to close.
    #[must_use]
    pub fn revoke_capability(&self, capability_id: &str) -> usize {
        self.close_matching(|shared| shared.capability_id == capability_id)
    }

    /// Close every active stream bound to `instance`; returns how many streams
    /// were asked to close.
    #[must_use]
    pub fn revoke_instance(&self, instance: &GrantInstance) -> usize {
        self.close_matching(|shared| shared.instance.as_ref() == Some(instance))
    }

    /// The ids of the streams this manager currently holds.
    #[must_use]
    pub fn active_streams(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = lock(&self.streams).keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Every audit record written so far.
    #[must_use]
    pub fn audit_events(&self) -> Vec<TunnelAuditEvent> {
        lock(&self.audit).clone()
    }

    /// Wait until the stream's audit record exists and return it.
    pub async fn closed_event(&self, stream_id: u32) -> Option<TunnelAuditEvent> {
        loop {
            if let Some(event) = lock(&self.audit)
                .iter()
                .find(|event| event.stream_id == stream_id)
                .cloned()
            {
                return Some(event);
            }
            self.audit_notify.notified().await;
        }
    }

    fn stream(&self, stream_id: u32) -> Result<Arc<StreamShared>, TunnelError> {
        lock(&self.streams)
            .get(&stream_id)
            .cloned()
            .ok_or(TunnelError::UnknownStream(stream_id))
    }

    fn consume_capability(&self, claims: &GrantClaims, now: Timestamp) -> Result<(), TunnelError> {
        let id = claims.id().to_string();
        let now_second = now.as_second();
        let mut used = lock(&self.used_capabilities);
        used.retain(|_, expires_at| *expires_at > now_second);
        if used.contains_key(&id) {
            return Err(TunnelError::Unauthorized);
        }
        used.insert(id, claims.expires_at());
        Ok(())
    }

    fn check_open_rate(&self, now: Timestamp) -> Result<(), TunnelError> {
        let max = self.limits.max_open_rate_per_minute();
        let now_second = now.as_second();
        let mut opened = lock(&self.opened);
        while let Some(oldest) = opened.front() {
            if oldest.as_second() <= now_second - 60 {
                opened.pop_front();
            } else {
                break;
            }
        }
        if opened.len() >= max {
            return Err(TunnelError::LimitExceeded("open rate".to_owned()));
        }
        opened.push_back(now);
        Ok(())
    }

    fn check_open_streams(&self) -> Result<(), TunnelError> {
        if lock(&self.streams).len() >= self.limits.max_open_streams() {
            return Err(TunnelError::LimitExceeded("open streams".to_owned()));
        }
        Ok(())
    }

    fn close_matching(&self, matches: impl Fn(&StreamShared) -> bool) -> usize {
        let streams: Vec<Arc<StreamShared>> = lock(&self.streams).values().cloned().collect();
        let mut closed = 0;
        for shared in streams {
            if matches(&shared) && shared.close_requested().is_none() {
                shared.request_close(TunnelCloseReason::Revoked);
                closed += 1;
            }
        }
        closed
    }
}

impl Drop for TunnelManager {
    fn drop(&mut self) {
        for shared in lock(&self.streams).values() {
            if shared.close_requested().is_none() {
                shared.request_close(TunnelCloseReason::Cancelled);
            }
        }
    }
}

struct StreamTask {
    shared: Arc<StreamShared>,
    outbound: mpsc::Sender<TunnelOutput>,
    streams: Arc<Mutex<HashMap<u32, Arc<StreamShared>>>>,
    audit: Arc<Mutex<Vec<TunnelAuditEvent>>>,
    audit_notify: Arc<Notify>,
    clock: Arc<dyn Clock>,
    timers: Arc<dyn TunnelTimers>,
    opened_at: Timestamp,
}

impl StreamTask {
    async fn run(
        self,
        mut stream: Box<dyn TunnelStream>,
        mut output: Pin<Box<dyn Stream<Item = Vec<u8>> + Send>>,
    ) {
        let limits = self.shared.limits;
        let absolute_deadline = add_timeout(self.opened_at, limits.absolute_timeout());
        let absolute = self.timers.wait_until(absolute_deadline);
        tokio::pin!(absolute);
        let reason = loop {
            let idle_deadline = add_timeout(self.clock.now(), limits.idle_timeout());
            let idle = self.timers.wait_until(idle_deadline);
            tokio::pin!(idle);
            tokio::select! {
                biased;
                () = self.shared.close_notify.notified() => {
                    break self
                        .shared
                        .close_requested()
                        .unwrap_or(TunnelCloseReason::Cancelled);
                }
                () = &mut absolute => break TunnelCloseReason::AbsoluteTimeout,
                () = self.shared.activity.notified() => {}
                () = &mut idle => break TunnelCloseReason::IdleTimeout,
                chunk = output.next() => match chunk {
                    Some(chunk) => {
                        if let Err(reason) = self.forward(chunk).await {
                            break reason;
                        }
                    }
                    None => break TunnelCloseReason::Completed,
                },
            }
        };
        self.shared.request_close(reason);
        stream.close().await;
        {
            let mut streams = lock(&self.streams);
            if streams
                .get(&self.shared.stream_id)
                .is_some_and(|entry| Arc::ptr_eq(entry, &self.shared))
            {
                streams.remove(&self.shared.stream_id);
            }
        }
        let event = TunnelAuditEvent {
            stream_id: self.shared.stream_id,
            kind: self.shared.kind,
            capability_id: self.shared.capability_id.clone(),
            opened_at: self.opened_at,
            closed_at: Some(self.clock.now()),
            reason,
            bytes_in: self.shared.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.shared.bytes_out.load(Ordering::Relaxed),
        };
        lock(&self.audit).push(event);
        self.audit_notify.notify_one();
        let _ = self.outbound.send(TunnelOutput::Closed(reason)).await;
    }

    async fn forward(&self, chunk: Vec<u8>) -> Result<(), TunnelCloseReason> {
        if chunk.is_empty() {
            return Ok(());
        }
        let max_frame = self.shared.limits.max_frame_bytes();
        for part in chunk.chunks(max_frame) {
            let len = u64::try_from(part.len()).unwrap_or(u64::MAX);
            let sent = self.shared.bytes_out.load(Ordering::Relaxed);
            if sent.saturating_add(len) > self.shared.limits.max_stream_bytes() {
                return Err(TunnelCloseReason::LimitExceeded);
            }
            if self
                .outbound
                .send(TunnelOutput::Data(part.to_vec()))
                .await
                .is_err()
            {
                return Err(TunnelCloseReason::Cancelled);
            }
            self.shared.bytes_out.fetch_add(len, Ordering::Relaxed);
            self.shared.activity.notify_one();
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
