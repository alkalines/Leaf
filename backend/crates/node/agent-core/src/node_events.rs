//! Node-originated `Event` controls over the authenticated panel channel.
//!
//! Components that report asynchronously to the panel (transfer callbacks,
//! activity, install logs, shim reports) publish through [`NodeEventHub`].
//! The hub is a durable outbox: every event is written atomically to disk
//! before it is sent, sent over an attached envelope as an `Event` control
//! carrying its unique event id, and removed only when the panel acknowledges
//! that id. Unacknowledged events survive a restart and are retried with the
//! same id after reconnecting or on a retry timer.

use std::collections::{HashSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use node_protocol::transfer::TransferCallbackPayload;
use node_protocol::{ControlMessage, ProtocolError};
use tokio::sync::mpsc::{self, error::TrySendError};

use crate::shim_events::{ShimEvent, ShimEventError, ShimEventKind, ShimEventSink};
use crate::transfer::TransferEventSink;

/// The default maximum number of unacknowledged events the outbox holds.
pub const DEFAULT_OUTBOX_CAPACITY: usize = 1024;

/// How long the outbox waits before resending unacknowledged events.
pub const DEFAULT_RETRY_INTERVAL: Duration = Duration::from_secs(5);

/// Durable, acknowledged event delivery over the authenticated panel channel.
pub struct NodeEventHub {
    path: Option<PathBuf>,
    capacity: usize,
    retry_interval: Duration,
    state: Arc<Mutex<HubState>>,
}

struct HubState {
    pending: Vec<ShimEvent>,
    acknowledged: VecDeque<String>,
    sender: Option<mpsc::Sender<ControlMessage>>,
    generation: u64,
}

impl Default for NodeEventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for NodeEventHub {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NodeEventHub")
            .field("attached", &self.is_attached())
            .field("pending", &self.pending().len())
            .field("durable", &self.path.is_some())
            .finish_non_exhaustive()
    }
}

impl NodeEventHub {
    /// Build an unattached, in-memory hub with the default capacity.
    #[must_use]
    pub fn new() -> Self {
        Self {
            path: None,
            capacity: DEFAULT_OUTBOX_CAPACITY,
            retry_interval: DEFAULT_RETRY_INTERVAL,
            state: Arc::new(Mutex::new(HubState {
                pending: Vec::new(),
                acknowledged: VecDeque::new(),
                sender: None,
                generation: 0,
            })),
        }
    }

    /// Open a durable outbox at `path`, reloading any unacknowledged events.
    ///
    /// The file holds one JSON event per line with owner-only permissions. A
    /// file with more events than `capacity` keeps the newest events and
    /// rewrites the file; a corrupt file is refused instead of silently
    /// dropping reports.
    ///
    /// # Errors
    ///
    /// Returns [`ShimEventError::Io`] when the file cannot be read or rewritten
    /// and [`ShimEventError::Corrupt`] when a line is not a shim event.
    pub fn open(path: impl Into<PathBuf>, capacity: usize) -> Result<Self, ShimEventError> {
        let path = path.into();
        let capacity = capacity.max(1);
        let mut pending = load_pending(&path)?;
        if pending.len() > capacity {
            let keep_from = pending.len() - capacity;
            pending = pending.split_off(keep_from);
            persist_pending(&path, &pending)?;
        }
        Ok(Self {
            path: Some(path),
            capacity,
            retry_interval: DEFAULT_RETRY_INTERVAL,
            state: Arc::new(Mutex::new(HubState {
                pending,
                acknowledged: VecDeque::new(),
                sender: None,
                generation: 0,
            })),
        })
    }

    /// Bound the number of unacknowledged events held at once.
    ///
    /// A full outbox refuses new events with [`ShimEventError::OutboxFull`]
    /// until the panel acknowledges older ones.
    #[must_use]
    pub fn with_capacity(mut self, capacity: usize) -> Self {
        self.capacity = capacity.max(1);
        self
    }

    /// How long to wait before resending unacknowledged events.
    ///
    /// A zero interval disables periodic retries; reconnecting still resends
    /// every pending event.
    #[must_use]
    pub fn with_retry_interval(mut self, interval: Duration) -> Self {
        self.retry_interval = interval;
        self
    }

    /// The outbox file path, when durable.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn lock(&self) -> MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Attach the outgoing control channel of a subscribed envelope and resend
    /// every pending event.
    pub async fn attach(&self, sender: mpsc::Sender<ControlMessage>) {
        let (generation, pending) = {
            let mut state = self.lock();
            state.sender = Some(sender.clone());
            state.generation = state.generation.wrapping_add(1);
            (state.generation, state.pending.clone())
        };
        self.send_pending(generation, &sender, &pending).await;
        self.spawn_retry(generation, sender);
    }

    /// Forget the attached control channel.
    pub fn detach(&self) {
        let mut state = self.lock();
        state.sender = None;
        state.generation = state.generation.wrapping_add(1);
    }

    /// Forget the attached control channel only when it is still `sender`.
    ///
    /// A connection that closes after a newer subscription replaced it must not
    /// detach the newer subscription's channel.
    pub fn detach_sender(&self, sender: &mpsc::Sender<ControlMessage>) {
        let mut state = self.lock();
        if state
            .sender
            .as_ref()
            .is_some_and(|current| current.same_channel(sender))
        {
            state.sender = None;
            state.generation = state.generation.wrapping_add(1);
        }
    }

    /// Whether a panel event channel is currently attached.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.lock().sender.is_some()
    }

    /// The unacknowledged events, in the order they were published.
    #[must_use]
    pub fn pending(&self) -> Vec<ShimEvent> {
        self.lock().pending.clone()
    }

    /// Record that the panel acknowledged `event_id`, removing it from the
    /// outbox and the durable file.
    ///
    /// Returns whether the event was still pending. A failed durable rewrite
    /// leaves the event pending so the node retries it; the panel deduplicates
    /// the retry by event id.
    #[must_use]
    pub fn acknowledge(&self, event_id: &str) -> bool {
        let mut state = self.lock();
        let Some(position) = state
            .pending
            .iter()
            .position(|event| event.event_id().as_str() == event_id)
        else {
            return false;
        };
        let mut next = state.pending.clone();
        next.remove(position);
        if let Some(path) = &self.path
            && persist_pending(path, &next).is_err()
        {
            return false;
        }
        state.pending = next;
        if state.acknowledged.len() >= self.capacity {
            state.acknowledged.pop_front();
        }
        state.acknowledged.push_back(event_id.to_owned());
        true
    }

    /// Persist and queue one event, then best-effort send it over the attached
    /// channel.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the event cannot be encoded,
    /// the outbox is full, or the durable file cannot be written.
    pub fn publish_event(&self, event: &ShimEvent) -> Result<(), DomainError> {
        self.enqueue_and_send(event)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }
    /// Whether the panel acknowledged `event_id` in this process.
    #[must_use]
    pub fn is_acknowledged(&self, event_id: &str) -> bool {
        self.lock()
            .acknowledged
            .iter()
            .any(|acknowledged| acknowledged == event_id)
    }

    fn enqueue_and_send(&self, event: &ShimEvent) -> Result<(), ShimEventError> {
        let message = event
            .to_control_message()
            .map_err(|error: ProtocolError| ShimEventError::Unavailable(error.to_string()))?;
        self.enqueue(event)?;
        let (sender, generation) = {
            let state = self.lock();
            (state.sender.clone(), state.generation)
        };
        let Some(sender) = sender else {
            return Ok(());
        };
        match sender.try_send(message) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Closed(_)) => {
                // The receiver went away; leave the event pending for the next
                // attach unless a newer subscription already replaced it.
                let mut state = self.lock();
                if state.generation == generation {
                    state.sender = None;
                    state.generation = state.generation.wrapping_add(1);
                }
            }
        }
        Ok(())
    }

    fn enqueue(&self, event: &ShimEvent) -> Result<(), ShimEventError> {
        let mut state = self.lock();
        if state
            .pending
            .iter()
            .any(|pending| pending.event_id() == event.event_id())
        {
            return Ok(());
        }
        if state.pending.len() >= self.capacity {
            return Err(ShimEventError::OutboxFull {
                capacity: self.capacity,
            });
        }
        let mut next = state.pending.clone();
        next.push(event.clone());
        if let Some(path) = &self.path {
            persist_pending(path, &next)?;
        }
        state.pending = next;
        Ok(())
    }

    async fn send_pending(
        &self,
        generation: u64,
        sender: &mpsc::Sender<ControlMessage>,
        events: &[ShimEvent],
    ) {
        for event in events {
            let still_pending = {
                let state = self.lock();
                state.generation == generation
                    && state.sender.is_some()
                    && state
                        .pending
                        .iter()
                        .any(|pending| pending.event_id() == event.event_id())
            };
            if !still_pending {
                continue;
            }
            let Ok(message) = event.to_control_message() else {
                continue;
            };
            if sender.send(message).await.is_err() {
                let mut state = self.lock();
                if state.generation == generation {
                    state.sender = None;
                }
                break;
            }
        }
    }

    fn spawn_retry(&self, generation: u64, sender: mpsc::Sender<ControlMessage>) {
        if self.retry_interval.is_zero() {
            return;
        }
        let state = Arc::clone(&self.state);
        let interval = self.retry_interval;
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                let pending = {
                    let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
                    if guard.generation != generation || guard.sender.is_none() {
                        break;
                    }
                    guard.pending.clone()
                };
                if pending.is_empty() {
                    continue;
                }
                let mut closed = false;
                for event in pending {
                    let still_pending = {
                        let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
                        guard.generation == generation
                            && guard
                                .pending
                                .iter()
                                .any(|current| current.event_id() == event.event_id())
                    };
                    if !still_pending {
                        continue;
                    }
                    let Ok(message) = event.to_control_message() else {
                        continue;
                    };
                    if sender.send(message).await.is_err() {
                        closed = true;
                        break;
                    }
                }
                if closed {
                    let mut guard = state.lock().unwrap_or_else(PoisonError::into_inner);
                    if guard.generation == generation {
                        guard.sender = None;
                    }
                    break;
                }
            }
        });
    }
}

#[async_trait]
impl ShimEventSink for NodeEventHub {
    async fn publish(&self, event: ShimEvent) -> Result<(), ShimEventError> {
        self.enqueue_and_send(&event)
    }
}

#[async_trait]
impl TransferEventSink for NodeEventHub {
    async fn publish(&self, callback: TransferCallbackPayload) -> Result<(), DomainError> {
        let payload = serde_json::to_value(&callback)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let event = ShimEvent::new(ShimEventKind::TransferCallback, payload);
        self.publish_event(&event)
    }
}
fn load_pending(path: &Path) -> Result<Vec<ShimEvent>, ShimEventError> {
    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(ShimEventError::Io {
                path: path.to_path_buf(),
                source: error,
            });
        }
    };
    let mut events = Vec::new();
    let mut seen = HashSet::new();
    for (index, line) in contents.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event =
            serde_json::from_str::<ShimEvent>(line).map_err(|error| ShimEventError::Corrupt {
                path: path.to_path_buf(),
                detail: format!("line {}: {error}", index + 1),
            })?;
        if seen.insert(event.event_id().clone()) {
            events.push(event);
        }
    }
    Ok(events)
}

/// Write the pending events atomically: a temporary file in the same
/// directory, fsynced, renamed over the outbox, then the directory fsynced.
fn persist_pending(path: &Path, events: &[ShimEvent]) -> Result<(), ShimEventError> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent).map_err(|error| ShimEventError::Io {
        path: path.to_path_buf(),
        source: error,
    })?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("node-events.jsonl");
    let temp_path = parent.join(format!(".{file_name}.tmp"));

    let mut contents = String::new();
    for event in events {
        let line = serde_json::to_string(event)
            .map_err(|error| ShimEventError::Unavailable(error.to_string()))?;
        contents.push_str(&line);
        contents.push('\n');
    }

    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp_path)
        .map_err(|error| ShimEventError::Io {
            path: temp_path.clone(),
            source: error,
        })?;
    if let Err(error) = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = std::fs::remove_file(&temp_path);
        return Err(ShimEventError::Io {
            path: temp_path,
            source: error,
        });
    }
    drop(file);
    if let Err(error) = std::fs::rename(&temp_path, path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(ShimEventError::Io {
            path: path.to_path_buf(),
            source: error,
        });
    }
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use node_protocol::ControlKind;
    use node_protocol::tunnel::TunnelInstanceRef;
    use serde_json::json;

    use super::*;

    fn event(kind: ShimEventKind, payload: serde_json::Value) -> ShimEvent {
        ShimEvent::new(kind, payload)
    }

    #[tokio::test]
    async fn an_unattached_hub_queues_events_until_attached() {
        let hub = NodeEventHub::new();
        assert!(!hub.is_attached());
        let published = event(ShimEventKind::InstallLog, json!({ "server": "srv-1" }));
        let id = published.event_id().as_str().to_owned();
        hub.publish_event(&published).expect("queued");
        assert_eq!(hub.pending().len(), 1);
        let (sender, mut receiver) = mpsc::channel(4);
        hub.attach(sender).await;
        let message = receiver.recv().await.expect("a control message");
        assert_eq!(message.kind(), ControlKind::Event);
        assert_eq!(message.payload()["event_id"], id);
    }

    #[tokio::test]
    async fn a_published_callback_carries_a_unique_event_id_and_records_the_ack() {
        let hub = NodeEventHub::new();
        let (sender, mut receiver) = mpsc::channel(4);
        hub.attach(sender).await;
        let callback = TransferCallbackPayload::completed(
            "transfer-1",
            TunnelInstanceRef::new("container", "leaf-abc").expect("a valid instance"),
        )
        .expect("a valid callback");
        TransferEventSink::publish(&hub, callback)
            .await
            .expect("publishes");
        let message = receiver.recv().await.expect("a control message");
        assert_eq!(message.kind(), ControlKind::Event);
        let event_id = message.payload()["event_id"]
            .as_str()
            .expect("an event id")
            .to_owned();
        assert_ne!(event_id, "");
        assert_eq!(message.payload()["kind"], "transfer_callback");
        assert!(!hub.is_acknowledged(&event_id));
        assert!(hub.acknowledge(&event_id));
        assert!(hub.is_acknowledged(&event_id));
    }

    #[tokio::test]
    async fn an_acknowledgement_clears_the_durable_outbox() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("node-events.jsonl");
        let hub = NodeEventHub::open(&path, 8).expect("opens");
        let (sender, mut receiver) = mpsc::channel(4);
        hub.attach(sender).await;
        let published = event(
            ShimEventKind::Activity,
            json!({ "event": "server:file.write" }),
        );
        let id = published.event_id().as_str().to_owned();
        hub.publish_event(&published).expect("publishes");
        let message = receiver.recv().await.expect("a control message");
        assert_eq!(message.payload()["event_id"], id);
        assert!(hub.acknowledge(&id));
        assert_eq!(hub.pending(), Vec::<ShimEvent>::new());

        let reopened = NodeEventHub::open(&path, 8).expect("reopens");
        assert_eq!(reopened.pending(), Vec::<ShimEvent>::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_acknowledgement_retries_the_same_event_id() {
        let hub = NodeEventHub::new().with_retry_interval(Duration::from_secs(5));
        let (sender, mut receiver) = mpsc::channel(8);
        hub.attach(sender).await;
        let published = event(ShimEventKind::InstallLog, json!({ "server": "srv-1" }));
        let id = published.event_id().as_str().to_owned();
        hub.publish_event(&published).expect("publishes");
        let first = receiver.recv().await.expect("the first delivery");
        assert_eq!(first.payload()["event_id"], id);

        tokio::time::advance(Duration::from_secs(5)).await;
        let retried = receiver.recv().await.expect("the retried delivery");
        assert_eq!(retried.payload()["event_id"], id);

        assert!(hub.acknowledge(&id));
        tokio::time::advance(Duration::from_secs(10)).await;
        assert!(
            receiver.try_recv().is_err(),
            "an acknowledged event is not resent"
        );
    }

    #[tokio::test]
    async fn the_outbox_survives_a_restart_and_resumes_after_reconnecting() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("node-events.jsonl");
        let published = event(
            ShimEventKind::ContainerStatus,
            json!({ "server": "srv-1", "state": "running" }),
        );
        let id = published.event_id().as_str().to_owned();
        {
            let hub = NodeEventHub::open(&path, 8).expect("opens");
            hub.publish_event(&published).expect("queued");
            assert_eq!(hub.pending(), vec![published.clone()]);
        }

        let reopened = NodeEventHub::open(&path, 8).expect("reopens");
        assert_eq!(reopened.pending(), vec![published]);
        let (sender, mut receiver) = mpsc::channel(4);
        reopened.attach(sender).await;
        let message = receiver.recv().await.expect("resumes sending");
        assert_eq!(message.kind(), ControlKind::Event);
        assert_eq!(message.payload()["event_id"], id);
    }

    #[tokio::test]
    async fn a_full_outbox_rejects_new_events() {
        let hub = NodeEventHub::new().with_capacity(2);
        ShimEventSink::publish(&hub, event(ShimEventKind::Reset, json!({})))
            .await
            .expect("first");
        ShimEventSink::publish(&hub, event(ShimEventKind::Reset, json!({})))
            .await
            .expect("second");
        let error = ShimEventSink::publish(&hub, event(ShimEventKind::Reset, json!({})))
            .await
            .expect_err("the outbox is full");
        assert!(
            matches!(error, ShimEventError::OutboxFull { capacity: 2 }),
            "{error}"
        );
        assert_eq!(hub.pending().len(), 2);

        let first_id = hub.pending()[0].event_id().as_str().to_owned();
        assert!(hub.acknowledge(&first_id));
        ShimEventSink::publish(&hub, event(ShimEventKind::Reset, json!({})))
            .await
            .expect("room again");
        assert_eq!(hub.pending().len(), 2);
    }

    #[tokio::test]
    async fn an_acknowledged_event_is_not_sent_again_on_reconnect() {
        let hub = NodeEventHub::new();
        let (sender, mut receiver) = mpsc::channel(4);
        hub.attach(sender).await;
        let published = event(ShimEventKind::ArchiveCallback, json!({ "server": "srv-1" }));
        let id = published.event_id().as_str().to_owned();
        hub.publish_event(&published).expect("publishes");
        let _ = receiver.recv().await.expect("first delivery");
        assert!(hub.acknowledge(&id));
        hub.detach();

        let (sender, mut receiver) = mpsc::channel(4);
        hub.attach(sender).await;
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_durable_outbox_is_owner_only_and_leaves_no_temp_file() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("node-events.jsonl");
        let hub = NodeEventHub::open(&path, 8).expect("opens");
        hub.publish_event(&event(ShimEventKind::Reset, json!({})))
            .expect("persisted");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let entries: Vec<_> = std::fs::read_dir(directory.path())
            .expect("reads the directory")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("node-events.jsonl")]);
    }

    #[tokio::test]
    async fn an_old_connection_does_not_detach_a_newer_subscription() {
        let hub = NodeEventHub::new();
        let (first, _first_rx) = mpsc::channel(4);
        hub.attach(first.clone()).await;
        let (second, mut second_rx) = mpsc::channel(4);
        hub.attach(second).await;
        hub.detach_sender(&first);
        assert!(hub.is_attached());
        let published = event(ShimEventKind::Reset, json!({}));
        hub.publish_event(&published).expect("publishes");
        let message = second_rx.recv().await.expect("the newer channel receives");
        assert_eq!(message.payload()["event_id"], published.event_id().as_str());
    }
}
