use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use ed25519_dalek::SigningKey;
use futures::Stream;
use jiff::Timestamp;
use leaf_kernel::clock::FixedClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance, GrantPublicKey};
use tokio::sync::mpsc;

use super::{
    ManualTimers, TunnelAttachment, TunnelAttachments, TunnelCloseReason, TunnelError, TunnelKind,
    TunnelLimits, TunnelManager, TunnelOutput, TunnelRequest, TunnelStream,
};
use crate::grants::{NODE_GRANT_AUDIENCE, NodeGrantAuthority};

const NODE: &str = "node-1";

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).expect("a valid timestamp")
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public_key(key: &SigningKey) -> GrantPublicKey {
    GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
}

fn authority(key: &SigningKey) -> Arc<NodeGrantAuthority> {
    Arc::new(NodeGrantAuthority::for_node(public_key(key), NODE).expect("a valid authority"))
}

fn claims(kind: TunnelKind) -> GrantClaims {
    GrantClaims::new(NODE_GRANT_AUDIENCE, NODE, kind.action(), 1_000, 1_600)
        .expect("valid claims")
        .single_use()
}

fn token_for(key: &SigningKey, claims: &GrantClaims) -> String {
    claims.sign(key).expect("signs the grant")
}

fn console_token(key: &SigningKey) -> String {
    token_for(key, &claims(TunnelKind::Console))
}

fn request(stream_id: u32, kind: TunnelKind, token: &str) -> TunnelRequest {
    TunnelRequest::new(stream_id, kind, token).expect("a valid request")
}

/// A fake local attachment whose output and input channels the test drives.
#[derive(Clone, Default)]
struct FakeAttachment {
    output: Arc<Mutex<Vec<mpsc::Sender<Vec<u8>>>>>,
    input: Arc<Mutex<Vec<mpsc::Receiver<Vec<u8>>>>>,
    requests: Arc<Mutex<Vec<TunnelRequest>>>,
    closes: Arc<AtomicUsize>,
    fail: Option<DomainError>,
}

impl FakeAttachment {
    fn new() -> Self {
        Self::default()
    }

    fn failing(error: DomainError) -> Self {
        Self {
            fail: Some(error),
            ..Self::default()
        }
    }

    fn opened(&self) -> usize {
        self.requests.lock().expect("not poisoned").len()
    }

    fn requests(&self) -> Vec<TunnelRequest> {
        self.requests.lock().expect("not poisoned").clone()
    }

    fn closes(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }

    fn take_output(&self) -> mpsc::Sender<Vec<u8>> {
        self.output.lock().expect("not poisoned").remove(0)
    }

    fn take_input(&self) -> mpsc::Receiver<Vec<u8>> {
        self.input.lock().expect("not poisoned").remove(0)
    }
}

#[async_trait]
impl TunnelAttachment for FakeAttachment {
    async fn open(
        &self,
        request: &TunnelRequest,
        _action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, DomainError> {
        self.requests
            .lock()
            .expect("not poisoned")
            .push(request.clone());
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        let (output_tx, output_rx) = mpsc::channel(16);
        let (input_tx, input_rx) = mpsc::channel(limits.max_in_flight_frames().max(1));
        self.output.lock().expect("not poisoned").push(output_tx);
        self.input.lock().expect("not poisoned").push(input_rx);
        Ok(Box::new(FakeStream {
            output: Some(output_rx),
            input: Some(input_tx),
            closes: Arc::clone(&self.closes),
        }))
    }
}

struct FakeStream {
    output: Option<mpsc::Receiver<Vec<u8>>>,
    input: Option<mpsc::Sender<Vec<u8>>>,
    closes: Arc<AtomicUsize>,
}

#[async_trait]
impl TunnelStream for FakeStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let output = self.output.take().expect("output is taken once");
        Box::pin(futures::stream::unfold(output, |mut output| async move {
            output.recv().await.map(|chunk| (chunk, output))
        }))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input.take().expect("input is taken once")
    }

    async fn close(&mut self) {
        self.closes.fetch_add(1, Ordering::SeqCst);
    }
}

fn timed_manager(
    key: &SigningKey,
    attachment: FakeAttachment,
    limits: TunnelLimits,
) -> (TunnelManager, FixedClock, Arc<ManualTimers>) {
    let clock = FixedClock::new(at(1_100));
    let timers = Arc::new(ManualTimers::new(Arc::new(clock.clone())));
    let manager = TunnelManager::new(Arc::new(clock.clone()))
        .with_authority(authority(key))
        .with_attachments(TunnelAttachments::new().with(TunnelKind::Console, Arc::new(attachment)))
        .with_limits(limits)
        .with_timers(timers.clone());
    (manager, clock, timers)
}

fn manager_with(
    key: &SigningKey,
    attachment: FakeAttachment,
    limits: TunnelLimits,
) -> TunnelManager {
    TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
        .with_authority(authority(key))
        .with_attachments(TunnelAttachments::new().with(TunnelKind::Console, Arc::new(attachment)))
        .with_limits(limits)
}

fn console_manager(key: &SigningKey, attachment: FakeAttachment) -> TunnelManager {
    manager_with(key, attachment, TunnelLimits::default())
}

async fn next_data(handle: &mut super::TunnelHandle) -> Vec<u8> {
    match handle.next_output().await {
        Some(TunnelOutput::Data(data)) => data,
        other => panic!("expected data, got {other:?}"),
    }
}

async fn expect_closed(handle: &mut super::TunnelHandle) -> TunnelCloseReason {
    match handle.next_output().await {
        Some(TunnelOutput::Closed(reason)) => reason,
        other => panic!("expected a closed stream, got {other:?}"),
    }
}

fn parse_instance(kind: &str, id: &str) -> GrantInstance {
    GrantInstance::new(kind, id).expect("a valid instance")
}

#[test]
fn tunnel_limits_defaults_and_bounds_are_validated() {
    let defaults = TunnelLimits::default();
    assert_eq!(
        defaults.max_frame_bytes(),
        node_protocol::MAX_FRAME_CHUNK_BYTES
    );
    assert!(defaults.max_stream_bytes() > 0);
    assert!(defaults.max_in_flight_frames() > 0);
    assert!(defaults.idle_timeout() > Duration::ZERO);
    assert!(defaults.absolute_timeout() > defaults.idle_timeout());
    assert!(defaults.max_open_streams() > 0);
    assert!(defaults.max_open_rate_per_minute() > 0);

    for kind in TunnelKind::all() {
        let limits = TunnelLimits::for_kind(kind);
        assert!(limits.max_stream_bytes() > 0);
        assert!(limits.max_frame_bytes() <= node_protocol::MAX_FRAME_CHUNK_BYTES);
    }

    assert!(matches!(
        TunnelLimits::default().with_max_frame_bytes(0),
        Err(DomainError::Validation {
            field: "max_frame_bytes",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_max_frame_bytes(node_protocol::MAX_FRAME_CHUNK_BYTES + 1),
        Err(DomainError::Validation {
            field: "max_frame_bytes",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_max_stream_bytes(0),
        Err(DomainError::Validation {
            field: "max_stream_bytes",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_max_in_flight_frames(0),
        Err(DomainError::Validation {
            field: "max_in_flight_frames",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_idle_timeout(Duration::ZERO),
        Err(DomainError::Validation {
            field: "idle_timeout",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_absolute_timeout(Duration::ZERO),
        Err(DomainError::Validation {
            field: "absolute_timeout",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_max_open_streams(0),
        Err(DomainError::Validation {
            field: "max_open_streams",
            ..
        })
    ));
    assert!(matches!(
        TunnelLimits::default().with_max_open_rate_per_minute(0),
        Err(DomainError::Validation {
            field: "max_open_rate_per_minute",
            ..
        })
    ));
}

#[tokio::test]
async fn a_valid_capability_opens_one_stream_and_attaches_it() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let instance = parse_instance("vm", "leaf-1");
    let claims = claims(TunnelKind::Console)
        .with_instance(instance.clone())
        .with_resource("/srv/console")
        .expect("a resource")
        .with_max_size(1_024);
    let token = token_for(&key, &claims);
    let request = request(5, TunnelKind::Console, &token)
        .with_instance(instance)
        .with_resource("/srv/console")
        .expect("a resource")
        .with_size(512);

    let handle = manager
        .open(request, at(1_100))
        .await
        .expect("a valid capability opens the stream");

    assert_eq!(handle.stream_id(), 5);
    assert_eq!(handle.kind(), TunnelKind::Console);
    assert_eq!(attachment.opened(), 1);
    assert_eq!(attachment.requests()[0].kind(), TunnelKind::Console);
    assert_eq!(manager.active_streams(), vec![5]);
}
#[tokio::test]
async fn file_capability_uses_file_action_and_binds_path_and_size() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
        .with_authority(authority(&key))
        .with_attachments(
            TunnelAttachments::new().with(TunnelKind::File, Arc::new(attachment.clone())),
        );
    let instance = parse_instance("vm", "leaf-1");
    let claims = GrantClaims::new(NODE_GRANT_AUDIENCE, NODE, "file.download", 1_000, 1_600)
        .expect("valid claims")
        .with_instance(instance.clone())
        .with_resource("/srv/file.txt")
        .expect("a resource")
        .with_max_size(1_024)
        .single_use();
    let token = token_for(&key, &claims);
    let request = request(5, TunnelKind::File, &token)
        .with_instance(instance)
        .with_resource("/srv/file.txt")
        .expect("a resource")
        .with_size(512);

    let handle = manager
        .open(request, at(1_100))
        .await
        .expect("a file capability opens a file stream");

    assert_eq!(handle.kind(), TunnelKind::File);
    assert_eq!(attachment.opened(), 1);
    assert_eq!(attachment.requests()[0].kind(), TunnelKind::File);
}

#[tokio::test]
async fn file_stream_rejects_a_tunnel_file_action_capability() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
        .with_authority(authority(&key))
        .with_attachments(
            TunnelAttachments::new().with(TunnelKind::File, Arc::new(attachment.clone())),
        );
    let token = token_for(&key, &claims(TunnelKind::File));

    let error = manager
        .open(request(5, TunnelKind::File, &token), at(1_100))
        .await
        .expect_err("a file stream needs a file action");

    assert_eq!(error, TunnelError::WrongKind);
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn an_expired_capability_is_refused_without_opening_an_attachment() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);

    let error = manager
        .open(request(5, TunnelKind::Console, &token), at(1_600))
        .await
        .expect_err("an expired capability is refused");

    assert_eq!(error, TunnelError::Unauthorized);
    assert_eq!(attachment.opened(), 0);
    assert_eq!(manager.active_streams(), Vec::<u32>::new());
}

#[tokio::test]
async fn a_capability_for_another_node_audience_key_instance_resource_or_size_is_refused() {
    let key = signing_key(7);
    let foreign = signing_key(9);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let now = at(1_100);

    let wrong_node = GrantClaims::new(
        NODE_GRANT_AUDIENCE,
        "node-2",
        "tunnel.console",
        1_000,
        1_600,
    )
    .expect("valid claims")
    .sign(&key)
    .expect("signs");
    let wrong_audience = GrantClaims::new("other-audience", NODE, "tunnel.console", 1_000, 1_600)
        .expect("valid claims")
        .sign(&key)
        .expect("signs");
    let foreign_signature = claims(TunnelKind::Console).sign(&foreign).expect("signs");
    let bound = claims(TunnelKind::Console)
        .with_instance(parse_instance("vm", "leaf-a"))
        .with_resource("/srv/a")
        .expect("a resource")
        .with_max_size(10);
    let bound_token = token_for(&key, &bound);

    let refused = [
        request(1, TunnelKind::Console, &wrong_node),
        request(2, TunnelKind::Console, &wrong_audience),
        request(3, TunnelKind::Console, &foreign_signature),
        request(4, TunnelKind::Console, &bound_token).with_instance(parse_instance("vm", "leaf-b")),
        request(5, TunnelKind::Console, &bound_token)
            .with_instance(parse_instance("vm", "leaf-a"))
            .with_resource("/srv/b")
            .expect("a resource"),
        request(6, TunnelKind::Console, &bound_token)
            .with_instance(parse_instance("vm", "leaf-a"))
            .with_resource("/srv/a")
            .expect("a resource")
            .with_size(11),
    ];
    for candidate in refused {
        let stream_id = candidate.stream_id();
        let error = manager
            .open(candidate, now)
            .await
            .expect_err("a mismatched capability is refused");
        assert_eq!(error, TunnelError::Unauthorized, "stream {stream_id}");
    }
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn a_capability_for_another_stream_kind_is_refused() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = token_for(&key, &claims(TunnelKind::Vnc));

    let error = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect_err("a VNC capability does not open a console stream");

    assert_eq!(error, TunnelError::WrongKind);
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn a_replayed_capability_is_refused() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);

    manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("the first use opens the stream");
    let error = manager
        .open(request(6, TunnelKind::Console, &token), at(1_100))
        .await
        .expect_err("a replayed capability is refused");

    assert_eq!(error, TunnelError::Unauthorized);
    assert_eq!(attachment.opened(), 1);
}

#[tokio::test]
async fn a_manager_without_a_grant_authority_refuses_every_open() {
    let attachment = FakeAttachment::new();
    let manager = TunnelManager::new(Arc::new(FixedClock::new(at(1_100)))).with_attachments(
        TunnelAttachments::new().with(TunnelKind::Console, Arc::new(attachment.clone())),
    );

    let error = manager
        .open(request(5, TunnelKind::Console, "token"), at(1_100))
        .await
        .expect_err("no verifier means no tunnel");

    assert_eq!(error, TunnelError::Unauthorized);
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn a_kind_without_a_local_provider_reports_the_attachment_unavailable() {
    let key = signing_key(7);
    let manager = TunnelManager::new(Arc::new(FixedClock::new(at(1_100))))
        .with_authority(authority(&key))
        .with_attachments(TunnelAttachments::new());
    let token = console_token(&key);

    let error = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect_err("no attachment is registered");

    assert!(
        matches!(error, TunnelError::AttachmentUnavailable(_)),
        "{error:?}"
    );
}

#[tokio::test]
async fn an_attachment_failure_is_reported_unavailable() {
    let key = signing_key(7);
    let attachment = FakeAttachment::failing(DomainError::unsupported("console"));
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);

    let error = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect_err("the attachment refused");

    assert!(
        matches!(error, TunnelError::AttachmentUnavailable(_)),
        "{error:?}"
    );
    assert_eq!(attachment.opened(), 1);
    assert_eq!(manager.active_streams(), Vec::<u32>::new());
}

#[tokio::test]
async fn output_chunks_are_split_to_the_frame_bound() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_frame_bytes(4)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let output = attachment.take_output();

    output.send(b"abcdefghij".to_vec()).await.expect("sends");
    assert_eq!(next_data(&mut handle).await, b"abcd");
    assert_eq!(next_data(&mut handle).await, b"efgh");
    assert_eq!(next_data(&mut handle).await, b"ij");
}

#[tokio::test]
async fn input_chunks_are_split_to_the_frame_bound() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_frame_bytes(4)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let _handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let mut input = attachment.take_input();

    manager
        .send_input(5, b"abcdefghij")
        .expect("input is accepted");

    assert_eq!(input.recv().await.expect("a chunk"), b"abcd");
    assert_eq!(input.recv().await.expect("a chunk"), b"efgh");
    assert_eq!(input.recv().await.expect("a chunk"), b"ij");
}

#[tokio::test]
async fn the_stream_byte_limit_closes_the_output_direction() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_stream_bytes(8)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let output = attachment.take_output();

    output.send(b"abcd".to_vec()).await.expect("sends");
    output.send(b"efgh".to_vec()).await.expect("sends");
    output.send(b"ij".to_vec()).await.expect("sends");

    assert_eq!(next_data(&mut handle).await, b"abcd");
    assert_eq!(next_data(&mut handle).await, b"efgh");
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::LimitExceeded
    );

    let audit = manager
        .closed_event(5)
        .await
        .expect("the stream is audited");
    assert_eq!(audit.reason, TunnelCloseReason::LimitExceeded);
    assert_eq!(audit.bytes_out, 8);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn the_stream_byte_limit_closes_the_input_direction() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_stream_bytes(8)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let _input = attachment.take_input();

    manager
        .send_input(5, b"abcdefgh")
        .expect("within the bound");
    let error = manager
        .send_input(5, b"i")
        .expect_err("one byte over the bound");
    assert!(matches!(error, TunnelError::LimitExceeded(_)), "{error:?}");

    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::LimitExceeded
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::LimitExceeded);
    assert_eq!(audit.bytes_in, 8);
}

#[tokio::test]
async fn the_max_open_stream_limit_refuses_another_stream() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_open_streams(1)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let first = console_token(&key);
    let second = claims(TunnelKind::Console)
        .with_id(leaf_kernel::grants::GrantId::generate())
        .sign(&key)
        .expect("signs");

    manager
        .open(request(1, TunnelKind::Console, &first), at(1_100))
        .await
        .expect("the first stream opens");
    let error = manager
        .open(request(2, TunnelKind::Console, &second), at(1_100))
        .await
        .expect_err("the second stream exceeds the open limit");

    assert!(matches!(error, TunnelError::LimitExceeded(_)), "{error:?}");
    assert_eq!(attachment.opened(), 1);
}

#[tokio::test]
async fn the_open_rate_limit_refuses_rapid_opens_and_recovers_after_a_minute() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_open_rate_per_minute(2)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let first = console_token(&key);
    let second = console_token(&key);
    let third = console_token(&key);
    let fourth = console_token(&key);

    manager
        .open(request(1, TunnelKind::Console, &first), at(1_100))
        .await
        .expect("opens");
    manager
        .open(request(2, TunnelKind::Console, &second), at(1_100))
        .await
        .expect("opens");
    let error = manager
        .open(request(3, TunnelKind::Console, &third), at(1_100))
        .await
        .expect_err("the third open inside a minute is refused");
    assert!(matches!(error, TunnelError::LimitExceeded(_)), "{error:?}");

    manager
        .open(request(4, TunnelKind::Console, &fourth), at(1_161))
        .await
        .expect("the rate window moved on");
    assert_eq!(attachment.opened(), 3);
}

#[tokio::test]
async fn a_slow_input_consumer_is_cancelled() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_in_flight_frames(1)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let _input = attachment.take_input();

    manager.send_input(5, b"a").expect("fills the input queue");
    let error = manager
        .send_input(5, b"b")
        .expect_err("a full input queue cancels the stream");
    assert!(matches!(error, TunnelError::LimitExceeded(_)), "{error:?}");

    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::SlowConsumer
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::SlowConsumer);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn bounded_output_backpressures_without_dropping_chunks() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_max_in_flight_frames(1)
        .expect("valid bound");
    let manager = manager_with(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let output = attachment.take_output();

    output.send(b"first".to_vec()).await.expect("sends");
    output.send(b"second".to_vec()).await.expect("sends");
    output.send(b"third".to_vec()).await.expect("sends");

    assert_eq!(next_data(&mut handle).await, b"first");
    assert!(
        handle.try_next_output().is_none(),
        "the bounded channel holds the producer while the consumer is slow"
    );
    assert_eq!(next_data(&mut handle).await, b"second");
    assert_eq!(next_data(&mut handle).await, b"third");
}

#[tokio::test]
async fn the_idle_timeout_closes_an_inactive_stream() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_idle_timeout(Duration::from_secs(10))
        .expect("valid bound")
        .with_absolute_timeout(Duration::from_secs(3_600))
        .expect("valid bound");
    let (manager, clock, timers) = timed_manager(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    tokio::task::yield_now().await;

    clock.advance(9);
    timers.wake();
    tokio::task::yield_now().await;
    assert!(
        handle.try_next_output().is_none(),
        "the stream is still idle"
    );

    clock.advance(2);
    timers.wake();
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::IdleTimeout
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::IdleTimeout);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn activity_resets_the_idle_timeout() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_idle_timeout(Duration::from_secs(10))
        .expect("valid bound")
        .with_absolute_timeout(Duration::from_secs(3_600))
        .expect("valid bound");
    let (manager, clock, timers) = timed_manager(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let _input = attachment.take_input();
    tokio::task::yield_now().await;

    clock.advance(6);
    manager.send_input(5, b"x").expect("activity");
    tokio::task::yield_now().await;
    clock.advance(6);
    timers.wake();
    tokio::task::yield_now().await;
    assert!(
        handle.try_next_output().is_none(),
        "input activity reset the idle deadline"
    );

    clock.advance(5);
    timers.wake();
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::IdleTimeout
    );
}

#[tokio::test]
async fn the_absolute_timeout_closes_a_busy_stream() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let limits = TunnelLimits::default()
        .with_idle_timeout(Duration::from_secs(10))
        .expect("valid bound")
        .with_absolute_timeout(Duration::from_secs(15))
        .expect("valid bound");
    let (manager, clock, timers) = timed_manager(&key, attachment.clone(), limits);
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let _input = attachment.take_input();
    tokio::task::yield_now().await;

    clock.advance(5);
    manager.send_input(5, b"x").expect("activity");
    tokio::task::yield_now().await;
    clock.advance(5);
    manager.send_input(5, b"y").expect("activity");
    tokio::task::yield_now().await;
    clock.advance(5);
    timers.wake();

    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::AbsoluteTimeout
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::AbsoluteTimeout);
}

#[tokio::test]
async fn cancelling_a_stream_stops_the_attachment() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");

    manager.cancel(5).expect("the stream is active");
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::Cancelled
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::Cancelled);
    assert_eq!(attachment.closes(), 1);
    assert_eq!(manager.active_streams(), Vec::<u32>::new());
    assert_eq!(
        manager.cancel(5).expect_err("the stream is gone"),
        TunnelError::UnknownStream(5)
    );
}

#[tokio::test]
async fn dropping_the_handle_cancels_the_stream() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);
    let handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");

    drop(handle);

    let audit = tokio::time::timeout(Duration::from_secs(5), manager.closed_event(5))
        .await
        .expect("the stream closes promptly")
        .expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::Cancelled);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn a_panel_close_marks_the_stream_panel_closed() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let token = console_token(&key);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");

    manager.close(5).expect("the stream is active");
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::PanelClosed
    );
    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::PanelClosed);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn revoking_a_capability_closes_only_the_matching_streams() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let first_claims = claims(TunnelKind::Console);
    let first_capability = first_claims.id().to_string();
    let first_token = token_for(&key, &first_claims);
    let second_token = console_token(&key);
    let mut first = manager
        .open(request(1, TunnelKind::Console, &first_token), at(1_100))
        .await
        .expect("opens");
    let _second = manager
        .open(request(2, TunnelKind::Console, &second_token), at(1_100))
        .await
        .expect("opens");

    assert_eq!(manager.revoke_capability(&first_capability), 1);

    assert_eq!(expect_closed(&mut first).await, TunnelCloseReason::Revoked);
    let audit = manager.closed_event(1).await.expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::Revoked);
    assert_eq!(audit.capability_id, first_capability);
    assert_eq!(manager.active_streams(), vec![2]);
}

#[tokio::test]
async fn revoking_an_instance_closes_only_the_matching_streams() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let first_instance = parse_instance("vm", "leaf-a");
    let second_instance = parse_instance("vm", "leaf-b");
    let first_token = token_for(
        &key,
        &claims(TunnelKind::Console).with_instance(first_instance.clone()),
    );
    let second_token = token_for(
        &key,
        &claims(TunnelKind::Console).with_instance(second_instance.clone()),
    );
    let mut first = manager
        .open(
            request(1, TunnelKind::Console, &first_token).with_instance(first_instance.clone()),
            at(1_100),
        )
        .await
        .expect("opens");
    let _second = manager
        .open(
            request(2, TunnelKind::Console, &second_token).with_instance(second_instance),
            at(1_100),
        )
        .await
        .expect("opens");
    assert_eq!(manager.revoke_instance(&first_instance), 1);

    assert_eq!(expect_closed(&mut first).await, TunnelCloseReason::Revoked);
    assert_eq!(manager.active_streams(), vec![2]);
}

#[tokio::test]
async fn the_audit_event_records_bytes_kind_capability_and_timestamps() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let manager = console_manager(&key, attachment.clone());
    let claims = claims(TunnelKind::Console);
    let capability_id = claims.id().to_string();
    let token = token_for(&key, &claims);
    let mut handle = manager
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");
    let output = attachment.take_output();
    let _input = attachment.take_input();

    output.send(b"hello".to_vec()).await.expect("sends");
    assert_eq!(next_data(&mut handle).await, b"hello");
    manager.send_input(5, b"abc").expect("input is accepted");
    manager.close(5).expect("closes");
    assert_eq!(
        expect_closed(&mut handle).await,
        TunnelCloseReason::PanelClosed
    );

    let audit = manager.closed_event(5).await.expect("audited");
    assert_eq!(audit.stream_id, 5);
    assert_eq!(audit.kind, TunnelKind::Console);
    assert_eq!(audit.capability_id, capability_id);
    assert_eq!(audit.opened_at, at(1_100));
    assert_eq!(audit.closed_at, Some(at(1_100)));
    assert_eq!(audit.reason, TunnelCloseReason::PanelClosed);
    assert_eq!(audit.bytes_in, 3);
    assert_eq!(audit.bytes_out, 5);
}

#[tokio::test]
async fn unknown_stream_operations_report_the_stream_id() {
    let key = signing_key(7);
    let manager = console_manager(&key, FakeAttachment::new());

    assert_eq!(
        manager.send_input(99, b"x").expect_err("unknown"),
        TunnelError::UnknownStream(99)
    );
    assert_eq!(
        manager.close(99).expect_err("unknown"),
        TunnelError::UnknownStream(99)
    );
    assert_eq!(
        manager.cancel(99).expect_err("unknown"),
        TunnelError::UnknownStream(99)
    );
}

#[tokio::test]
async fn dropping_a_connection_manager_cancels_its_streams() {
    let key = signing_key(7);
    let attachment = FakeAttachment::new();
    let template = console_manager(&key, attachment.clone());
    let connection = template.connection();
    let token = console_token(&key);
    let handle = connection
        .open(request(5, TunnelKind::Console, &token), at(1_100))
        .await
        .expect("opens");

    drop(connection);

    let audit = tokio::time::timeout(Duration::from_secs(5), template.closed_event(5))
        .await
        .expect("the stream closes promptly")
        .expect("audited");
    assert_eq!(audit.reason, TunnelCloseReason::Cancelled);
    assert_eq!(attachment.closes(), 1);
    drop(handle);
}

#[test]
fn tunnel_errors_map_to_stable_wire_codes() {
    assert_eq!(TunnelError::Unauthorized.code(), "unauthorized");
    assert_eq!(TunnelError::WrongKind.code(), "wrong_kind");
    assert_eq!(
        TunnelError::LimitExceeded("slow consumer".to_owned()).code(),
        "limit_exceeded"
    );
    assert_eq!(TunnelError::UnknownStream(5).code(), "unknown_stream");
    assert_eq!(TunnelError::Closed.code(), "closed");
    assert_eq!(TunnelError::TimedOut.code(), "timed_out");
    assert_eq!(
        TunnelError::AttachmentUnavailable("console".to_owned()).code(),
        "attachment_unavailable"
    );
    assert_eq!(TunnelCloseReason::IdleTimeout.as_str(), "idle_timeout");
    assert_eq!(
        TunnelCloseReason::AbsoluteTimeout.as_str(),
        "absolute_timeout"
    );
    assert_eq!(TunnelCloseReason::Revoked.as_str(), "revoked");
    assert_eq!(TunnelCloseReason::LimitExceeded.as_str(), "limit_exceeded");
    assert_eq!(TunnelCloseReason::SlowConsumer.as_str(), "slow_consumer");
    assert_eq!(TunnelCloseReason::Cancelled.as_str(), "cancelled");
    assert_eq_server_initiated();
}

fn assert_eq_server_initiated() {
    assert!(TunnelCloseReason::IdleTimeout.is_server_initiated());
    assert!(TunnelCloseReason::AbsoluteTimeout.is_server_initiated());
    assert!(TunnelCloseReason::Revoked.is_server_initiated());
    assert!(TunnelCloseReason::LimitExceeded.is_server_initiated());
    assert!(TunnelCloseReason::SlowConsumer.is_server_initiated());
    assert!(!TunnelCloseReason::PanelClosed.is_server_initiated());
    assert!(!TunnelCloseReason::Completed.is_server_initiated());
    assert!(!TunnelCloseReason::Cancelled.is_server_initiated());
}
