//! The versioned post-quantum envelope stream: handshake, typed JSON control
//! messages, bounded binary frames, and the unified tunnel streams inside one
//! bidirectional gRPC stream.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use agent_core::observed_state::{BootId, ObservedDelta, ObservedState, ObservedStateTracker};
use agent_core::{
    CapabilityState, DEFAULT_RESYNC_INTERVAL, NodeEventHub, NodeRuntime, SessionControlHub,
    TunnelCloseReason, TunnelError, TunnelHandle, TunnelManager, TunnelOutput, TunnelRequest,
};
use futures::{Stream, StreamExt};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_proto::agent::v1;
use node_protocol::event::EventAckPayload;
use node_protocol::observed_state::{
    PullStateSnapshotPayload, StateAckPayload, SubscribeObservedStatePayload,
};
use node_protocol::session_auth::{SessionRevokedPayload, SessionValidateResultPayload};
use node_protocol::tunnel::{
    TunnelClosePayload, TunnelOpenPayload, TunnelOpenedPayload, TunnelRejectedPayload,
    TunnelRevokedPayload,
};
use node_protocol::{
    BinaryFrame, ControlKind, ControlMessage, ProtocolError, ProtocolMessage, ProtocolSession,
};
use node_transport::ExporterBinding;
use pq_envelope::{EnvelopeError, HandshakeInit, NodeStaticKey};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tokio::task::AbortHandle;
use tokio_stream::wrappers::ReceiverStream;

use crate::config::NodeConfigApply;
use crate::observed::{ObservedStateSource, delta_control, snapshot_control_for};

/// How many outbound envelope frames may queue before the stream applies
/// backpressure.
const OUTBOUND_CAPACITY: usize = 16;

/// Read the TLS exporter binding node-transport attached to the request.
///
/// # Errors
///
/// Returns [`tonic::Code::FailedPrecondition`] when the request carries no
/// [`ExporterBinding`]; the envelope refuses to start without a TLS binding.
pub(crate) fn exporter_from_request<T>(
    request: &tonic::Request<T>,
) -> Result<ExporterBinding, tonic::Status> {
    request
        .extensions()
        .get::<ExporterBinding>()
        .cloned()
        .ok_or_else(|| {
            tonic::Status::failed_precondition("the envelope requires a TLS exporter context")
        })
}

/// What a control message produces on the connection loop.
enum ControlOutcome {
    /// A control message to send back to the panel.
    Reply(ControlMessage),
    /// A tunnel stream that opened; the loop replies `TunnelOpened` and starts
    /// forwarding the stream's output.
    Opened(TunnelHandle),
    /// No response, as for acknowledgements and revocations.
    Silent,
}

/// The node-side collaborators one envelope stream needs.
pub(crate) struct EnvelopeContext<'a> {
    /// The node runtime.
    pub(crate) runtime: &'a Arc<NodeRuntime>,
    /// The tunnel manager.
    pub(crate) tunnels: &'a TunnelManager,
    /// The direct-session control hub.
    pub(crate) session_control: Option<&'a Arc<SessionControlHub>>,
    /// The node event hub callbacks publish through.
    pub(crate) events: Option<&'a Arc<NodeEventHub>>,
    /// The observed-state source.
    pub(crate) observed: &'a ObservedStateSource,
    /// The node configuration apply seam, when wired.
    pub(crate) config: Option<&'a Arc<dyn NodeConfigApply>>,
    /// How often a periodic full snapshot is due.
    pub(crate) resync_interval: Duration,
    /// The node clock.
    pub(crate) clock: &'a Arc<dyn Clock>,
    /// The TLS exporter binding.
    pub(crate) exporter: &'a ExporterBinding,
}

/// The observed-state collaborators one connection loop owns.
struct ObservedStreamConfig {
    source: ObservedStateSource,
    resync_interval: Duration,
    clock: Arc<dyn Clock>,
}

/// Drive one envelope stream over `incoming` and return the node's outbound
/// frames.
///
/// The first frame must be the handshake init; it is accepted against
/// `node_key` with the exporter bound into the key schedule, and the reply is
/// queued before the returned stream yields. Every later frame must be a
/// sealed record; control messages are handled, binary frames are routed to
/// the matching tunnel stream, and any envelope or framing failure closes the
/// stream. Tunnel streams open through the context's manager, which this call
/// scopes to a fresh per-connection manager so dropping the connection cancels
/// its streams.
///
/// # Errors
///
/// Returns [`tonic::Status`] when the stream ends before the handshake, the
/// first frame is not a handshake init, or the handshake does not verify.
pub(crate) async fn serve<S>(
    node_key: &NodeStaticKey,
    context: EnvelopeContext<'_>,
    incoming: S,
) -> Result<
    impl Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + use<S>,
    tonic::Status,
>
where
    S: Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + 'static,
{
    let mut incoming = Box::pin(incoming);
    let first = incoming.next().await.ok_or_else(|| {
        tonic::Status::invalid_argument("the envelope stream ended before the handshake")
    })??;
    let Some(v1::envelope_frame::Payload::HandshakeInit(init)) = first.payload else {
        return Err(tonic::Status::invalid_argument(
            "the first envelope frame must be a handshake init",
        ));
    };
    let init = HandshakeInit {
        ephemeral_public: init.ephemeral_public,
        static_ciphertext: init.static_ciphertext,
    };
    let (reply, envelope_session) =
        pq_envelope::accept_handshake(node_key, &init, &context.exporter.bytes)
            .map_err(|_| tonic::Status::unauthenticated("the envelope handshake failed"))?;
    let session = ProtocolSession::new(envelope_session);

    let (outgoing, outgoing_rx) = mpsc::channel(OUTBOUND_CAPACITY);
    let reply_frame = v1::EnvelopeFrame {
        payload: Some(v1::envelope_frame::Payload::HandshakeReply(
            v1::EnvelopeHandshakeReply {
                ephemeral_ciphertext: reply.ephemeral_ciphertext,
            },
        )),
    };
    outgoing
        .send(Ok(reply_frame))
        .await
        .map_err(|_| tonic::Status::aborted("the envelope stream closed during the handshake"))?;

    let runtime = Arc::clone(context.runtime);
    let manager = context.tunnels.connection();
    let observed = ObservedStreamConfig {
        source: context.observed.clone(),
        resync_interval: context.resync_interval,
        clock: Arc::clone(context.clock),
    };
    let config = context.config.cloned();
    let session_control = context.session_control.cloned();
    let events = context.events.cloned();
    tokio::spawn(run_connection(
        runtime,
        manager,
        session_control,
        events,
        observed,
        config,
        incoming,
        outgoing,
        session,
    ));

    Ok(ReceiverStream::new(outgoing_rx))
}

/// Drive one established connection: incoming records, tunnel output, and
/// observed-state messages until the stream ends or a failure closes it.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the connection loop threads its per-connection collaborators and selects over every stream"
)]
async fn run_connection<S>(
    runtime: Arc<NodeRuntime>,
    manager: TunnelManager,
    session_control: Option<Arc<SessionControlHub>>,
    events: Option<Arc<NodeEventHub>>,
    observed: ObservedStreamConfig,
    config: Option<Arc<dyn NodeConfigApply>>,
    mut incoming: Pin<Box<S>>,
    outgoing: mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
    mut session: ProtocolSession,
) where
    S: Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + 'static,
{
    let (tunnel_tx, mut tunnel_rx) = mpsc::channel::<(u32, TunnelOutput)>(OUTBOUND_CAPACITY);
    let (state_tx, mut state_rx) = mpsc::channel::<(u64, ControlMessage)>(OUTBOUND_CAPACITY);
    let (control_tx, mut control_rx) = mpsc::channel::<ControlMessage>(OUTBOUND_CAPACITY);
    let mut observed_stream = ObservedStream::new(
        observed.source,
        observed.resync_interval,
        observed.clock,
        state_tx,
    );
    let mut sequences: HashMap<u32, u64> = HashMap::new();
    let mut session_control_attached = false;
    let mut events_attached = false;
    loop {
        tokio::select! {
            frame = incoming.next() => {
                let Some(Ok(frame)) = frame else {
                    break;
                };
                let Some(v1::envelope_frame::Payload::Record(record)) = frame.payload else {
                    let _ = outgoing
                        .send(Err(tonic::Status::invalid_argument(
                            "expected an envelope record",
                        )))
                        .await;
                    break;
                };
                let message = match session.open(&record) {
                    Ok(message) => message,
                    Err(error) => {
                        let _ = outgoing.send(Err(status_for_protocol_error(&error))).await;
                        break;
                    }
                };
                let keep_going = match message {
                    ProtocolMessage::Control(control) => {
                        let subscribed = control.kind() == ControlKind::SessionSubscribe;
                        let event_subscribed = control.kind() == ControlKind::EventSubscribe;
                        let keep_going = process_control(
                            &runtime,
                            &manager,
                            session_control.as_deref(),
                            events.as_deref(),
                            &control_tx,
                            &mut observed_stream,
                            config.as_deref(),
                            &control,
                            &mut session,
                            &outgoing,
                            &tunnel_tx,
                        )
                        .await;
                        if subscribed && keep_going {
                            session_control_attached = true;
                        }
                        if event_subscribed && keep_going {
                            events_attached = true;
                        }
                        keep_going
                    }
                    ProtocolMessage::Binary(frame) => {
                        process_binary(&manager, &frame, &mut session, &outgoing).await
                    }
                };
                if !keep_going {
                    break;
                }
            }
            event = tunnel_rx.recv() => {
                let Some((stream_id, output)) = event else {
                    continue;
                };
                if !forward_tunnel_output(
                    stream_id,
                    output,
                    &mut sequences,
                    &mut session,
                    &outgoing,
                )
                .await
                {
                    break;
                }
            }
            event = state_rx.recv() => {
                let Some((generation, message)) = event else {
                    continue;
                };
                // A new subscription bumps the generation; messages a
                // replaced task already queued must not leak into the
                // replacement stream.
                if generation != observed_stream.generation() {
                    continue;
                }
                if !send_control(&mut session, &outgoing, &message).await {
                    break;
                }
            }
            message = control_rx.recv() => {
                let Some(message) = message else {
                    continue;
                };
                if !send_control(&mut session, &outgoing, &message).await {
                    break;
                }
            }
        }
    }
    observed_stream.stop();
    if session_control_attached && let Some(hub) = &session_control {
        hub.detach();
    }
    if events_attached && let Some(hub) = &events {
        hub.detach_sender(&control_tx);
    }
}

/// Handle one control message and send its response. Returns whether the
/// connection keeps running.
#[expect(
    clippy::too_many_arguments,
    reason = "the control loop threads its per-connection collaborators explicitly"
)]
async fn process_control(
    runtime: &NodeRuntime,
    manager: &TunnelManager,
    session_control: Option<&SessionControlHub>,
    events: Option<&NodeEventHub>,
    control_tx: &mpsc::Sender<ControlMessage>,
    observed: &mut ObservedStream,
    config: Option<&dyn NodeConfigApply>,
    message: &ControlMessage,
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
    tunnel_tx: &mpsc::Sender<(u32, TunnelOutput)>,
) -> bool {
    let outcome = match handle_control(
        runtime,
        manager,
        session_control,
        events,
        control_tx,
        observed,
        config,
        message,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(status) => {
            let _ = outgoing.send(Err(status)).await;
            return false;
        }
    };
    match outcome {
        ControlOutcome::Reply(reply) => send_control(session, outgoing, &reply).await,
        ControlOutcome::Silent => true,
        ControlOutcome::Opened(handle) => {
            let stream_id = handle.stream_id();
            let reply = TunnelOpenedPayload::new(stream_id)
                .map_err(|error| error.to_string())
                .and_then(|payload| {
                    ControlMessage::from_payload(ControlKind::TunnelOpened, &payload)
                        .map_err(|error| error.to_string())
                });
            let reply = match reply {
                Ok(reply) => reply,
                Err(message) => {
                    let status = tonic::Status::internal(message);
                    let _ = outgoing.send(Err(status)).await;
                    return false;
                }
            };
            if !send_control(session, outgoing, &reply).await {
                return false;
            }
            let tunnel_tx = tunnel_tx.clone();
            tokio::spawn(async move {
                let mut handle = handle;
                while let Some(output) = handle.next_output().await {
                    let closed = matches!(output, TunnelOutput::Closed(_));
                    if tunnel_tx.send((stream_id, output)).await.is_err() {
                        break;
                    }
                    if closed {
                        break;
                    }
                }
            });
            true
        }
    }
}

/// Route one incoming binary frame into its tunnel stream. Returns whether the
/// connection keeps running.
async fn process_binary(
    manager: &TunnelManager,
    frame: &BinaryFrame,
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
) -> bool {
    let stream_id = frame.stream_id();
    let result = if frame.is_end() {
        if frame.data().is_empty() {
            manager.finish_input(stream_id)
        } else {
            manager
                .send_input(stream_id, frame.data())
                .and_then(|()| manager.finish_input(stream_id))
        }
    } else {
        manager.send_input(stream_id, frame.data())
    };
    match result {
        Err(TunnelError::UnknownStream(stream_id)) => {
            let message = format!("binary stream {stream_id} is not open");
            match error_control("unknown_stream", &message) {
                Ok(reply) => send_control(session, outgoing, &reply).await,
                Err(status) => {
                    let _ = outgoing.send(Err(status)).await;
                    false
                }
            }
        }
        // Limits and timeouts already close the stream, which emits the end
        // frame and a `TunnelClose` with the reason.
        Ok(()) | Err(_) => true,
    }
}

/// Seal and send one tunnel chunk or close, assigning the per-stream sequence.
async fn forward_tunnel_output(
    stream_id: u32,
    output: TunnelOutput,
    sequences: &mut HashMap<u32, u64>,
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
) -> bool {
    let sequence = {
        let next = sequences.entry(stream_id).or_default();
        let sequence = *next;
        *next += 1;
        sequence
    };
    match output {
        TunnelOutput::Data(chunk) => match BinaryFrame::new(stream_id, sequence, false, chunk) {
            Ok(frame) => send_binary(session, outgoing, &frame).await,
            Err(_) => false,
        },
        TunnelOutput::Closed(reason) => {
            let Ok(end) = BinaryFrame::new(stream_id, sequence, true, Vec::new()) else {
                return false;
            };
            if !send_binary(session, outgoing, &end).await {
                return false;
            }
            sequences.remove(&stream_id);
            if !reason.is_server_initiated() {
                return true;
            }
            let Ok(payload) = TunnelClosePayload::new(
                stream_id,
                Some(reason.as_str()),
                Some(close_message(reason)),
            ) else {
                return false;
            };
            match ControlMessage::from_payload(ControlKind::TunnelClose, &payload) {
                Ok(close) => send_control(session, outgoing, &close).await,
                Err(_) => false,
            }
        }
    }
}

fn close_message(reason: TunnelCloseReason) -> &'static str {
    match reason {
        TunnelCloseReason::Revoked => "tunnel stream was revoked",
        TunnelCloseReason::IdleTimeout => "tunnel stream went idle",
        TunnelCloseReason::AbsoluteTimeout => "tunnel stream reached its absolute timeout",
        TunnelCloseReason::LimitExceeded => "tunnel stream exceeded a limit",
        TunnelCloseReason::SlowConsumer => "tunnel stream consumer was too slow",
        TunnelCloseReason::PanelClosed
        | TunnelCloseReason::Completed
        | TunnelCloseReason::Cancelled => "tunnel stream closed",
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the control handler threads its per-connection collaborators explicitly"
)]
async fn handle_control(
    runtime: &NodeRuntime,
    manager: &TunnelManager,
    session_control: Option<&SessionControlHub>,
    events: Option<&NodeEventHub>,
    control_tx: &mpsc::Sender<ControlMessage>,
    observed: &mut ObservedStream,
    config: Option<&dyn NodeConfigApply>,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    match message.kind() {
        ControlKind::GetCapabilities => capabilities_control(runtime).map(ControlOutcome::Reply),
        ControlKind::ApplyConfig => crate::config::apply_config_control(
            config,
            &observed.source,
            observed.clock.now(),
            message,
        )
        .await
        .map(ControlOutcome::Reply),
        ControlKind::TunnelOpen => tunnel_open(manager, message).await,
        ControlKind::TunnelClose => tunnel_close(manager, message),
        ControlKind::TunnelRevoked => tunnel_revoked(manager, message),
        ControlKind::SessionSubscribe => {
            if let Some(hub) = session_control {
                hub.attach(control_tx.clone());
            }
            Ok(ControlOutcome::Silent)
        }
        ControlKind::EventSubscribe => {
            if let Some(hub) = events {
                hub.attach(control_tx.clone()).await;
            }
            Ok(ControlOutcome::Silent)
        }
        ControlKind::SessionValidateResult => session_validate_result(session_control, message),
        ControlKind::SessionRevoked => session_revoked(session_control, message),
        ControlKind::SubscribeObservedState => subscribe_observed(observed, message),
        ControlKind::PullStateSnapshot => pull_state_snapshot(observed, message),
        ControlKind::StateAck => acknowledge_state(observed, message),
        ControlKind::EventAck => event_ack(events, message),
        kind => error_control(
            "unsupported",
            &format!("control kind `{}` is not implemented", kind.as_str()),
        )
        .map(ControlOutcome::Reply),
    }
}

fn event_ack(
    events: Option<&NodeEventHub>,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<EventAckPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    if let Some(hub) = events {
        let _ = hub.acknowledge(payload.event_id());
    }
    Ok(ControlOutcome::Silent)
}

fn session_validate_result(
    hub: Option<&SessionControlHub>,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<SessionValidateResultPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    if let Some(hub) = hub {
        hub.complete(payload);
    }
    Ok(ControlOutcome::Silent)
}

fn session_revoked(
    hub: Option<&SessionControlHub>,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<SessionRevokedPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    if let Some(hub) = hub {
        hub.publish_revocation(payload);
    }
    Ok(ControlOutcome::Silent)
}

fn subscribe_observed(
    observed: &mut ObservedStream,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<SubscribeObservedStatePayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    observed.subscribe(payload);
    Ok(ControlOutcome::Silent)
}

fn pull_state_snapshot(
    observed: &ObservedStream,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    if let Err(error) = message.payload_as::<PullStateSnapshotPayload>() {
        return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
    }
    let tracker = observed.source.current();
    crate::observed::snapshot_control(&tracker)
        .map(ControlOutcome::Reply)
        .map_err(|error| tonic::Status::internal(error.to_string()))
}

fn acknowledge_state(
    observed: &ObservedStream,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<StateAckPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    // A foreign boot id or a future revision is ignored; the panel resyncs on
    // its own reconnect path, and refusing the ack would only drop the stream.
    if let Ok(boot_id) = BootId::parse(payload.boot_id()) {
        let _ = observed
            .source
            .current()
            .acknowledge(&boot_id, payload.revision());
    }
    Ok(ControlOutcome::Silent)
}

async fn tunnel_open(
    manager: &TunnelManager,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<TunnelOpenPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    let stream_id = payload.stream_id();
    let request = match tunnel_request(&payload) {
        Ok(request) => request,
        Err(error) => {
            return rejected(stream_id, "malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    match manager.open(request, manager.now()).await {
        Ok(handle) => Ok(ControlOutcome::Opened(handle)),
        Err(error) => {
            rejected(stream_id, error.code(), &error.to_string()).map(ControlOutcome::Reply)
        }
    }
}

fn tunnel_request(payload: &TunnelOpenPayload) -> Result<TunnelRequest, DomainError> {
    let mut request = TunnelRequest::new(
        payload.stream_id(),
        payload.kind(),
        payload.capability_token(),
    )?;
    if let Some(instance) = payload.instance() {
        request = request.with_instance(GrantInstance::new(instance.kind(), instance.id())?);
    }
    if let Some(resource) = payload.resource() {
        request = request.with_resource(resource)?;
    }
    if let Some(size) = payload.size() {
        request = request.with_size(size);
    }
    Ok(request)
}

fn tunnel_close(
    manager: &TunnelManager,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<TunnelClosePayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    match manager.close(payload.stream_id()) {
        Ok(()) => Ok(ControlOutcome::Silent),
        Err(error) => error_control(error.code(), &error.to_string()).map(ControlOutcome::Reply),
    }
}

fn tunnel_revoked(
    manager: &TunnelManager,
    message: &ControlMessage,
) -> Result<ControlOutcome, tonic::Status> {
    let payload = match message.payload_as::<TunnelRevokedPayload>() {
        Ok(payload) => payload,
        Err(error) => {
            return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
        }
    };
    if let Some(capability_id) = payload.capability_id() {
        let _ = manager.revoke_capability(capability_id);
    }
    if let Some(instance) = payload.instance() {
        let instance = match GrantInstance::new(instance.kind(), instance.id()) {
            Ok(instance) => instance,
            Err(error) => {
                return error_control("malformed", &error.to_string()).map(ControlOutcome::Reply);
            }
        };
        let _ = manager.revoke_instance(&instance);
    }
    Ok(ControlOutcome::Silent)
}

fn rejected(stream_id: u32, code: &str, message: &str) -> Result<ControlMessage, tonic::Status> {
    let payload = TunnelRejectedPayload::new(stream_id, code, message)
        .map_err(|error| tonic::Status::internal(error.to_string()))?;
    ControlMessage::from_payload(ControlKind::TunnelRejected, &payload)
        .map_err(|error| tonic::Status::internal(error.to_string()))
}

fn capabilities_control(runtime: &NodeRuntime) -> Result<ControlMessage, tonic::Status> {
    let entries: Vec<Value> = runtime
        .capabilities()
        .iter()
        .map(|((scope, operation), state)| {
            let (state_name, reason) = match state {
                CapabilityState::Ready => ("ready", ""),
                CapabilityState::Unavailable { reason } => ("unavailable", reason.as_str()),
                CapabilityState::Unsupported => ("unsupported", ""),
            };
            json!({
                "scope": scope.as_str(),
                "operation": operation.as_str(),
                "state": state_name,
                "reason": reason,
            })
        })
        .collect();
    ControlMessage::new(ControlKind::Capabilities, json!({ "entries": entries }))
        .map_err(|error| tonic::Status::internal(error.to_string()))
}

pub(crate) fn error_control(code: &str, message: &str) -> Result<ControlMessage, tonic::Status> {
    ControlMessage::new(
        ControlKind::Error,
        json!({ "code": code, "message": message }),
    )
    .map_err(|error| tonic::Status::internal(error.to_string()))
}

async fn send_control(
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
    message: &ControlMessage,
) -> bool {
    let record = match session.seal_control(message, None) {
        Ok(record) => record,
        Err(error) => {
            let _ = outgoing.send(Err(status_for_protocol_error(&error))).await;
            return false;
        }
    };
    outgoing.send(Ok(record_frame(record))).await.is_ok()
}

async fn send_binary(
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
    frame: &BinaryFrame,
) -> bool {
    let record = match session.seal_binary(frame, None) {
        Ok(record) => record,
        Err(error) => {
            let _ = outgoing.send(Err(status_for_protocol_error(&error))).await;
            return false;
        }
    };
    outgoing.send(Ok(record_frame(record))).await.is_ok()
}

fn record_frame(record: Vec<u8>) -> v1::EnvelopeFrame {
    v1::EnvelopeFrame {
        payload: Some(v1::envelope_frame::Payload::Record(record)),
    }
}

fn status_for_protocol_error(error: &ProtocolError) -> tonic::Status {
    match error {
        ProtocolError::Envelope(EnvelopeError::Authentication) => {
            tonic::Status::unauthenticated("the envelope record failed authentication")
        }
        _ => tonic::Status::aborted(error.to_string()),
    }
}

/// The observed-state subscription active on one envelope connection.
///
/// One subscription runs per connection: a new `SubscribeObservedState`
/// aborts the previous task and bumps the generation so messages the replaced
/// task already queued are discarded.
struct ObservedStream {
    source: ObservedStateSource,
    resync_interval: Duration,
    clock: Arc<dyn Clock>,
    sender: mpsc::Sender<(u64, ControlMessage)>,
    subscription: Option<AbortHandle>,
    generation: u64,
}

impl ObservedStream {
    fn new(
        source: ObservedStateSource,
        resync_interval: Duration,
        clock: Arc<dyn Clock>,
        sender: mpsc::Sender<(u64, ControlMessage)>,
    ) -> Self {
        let resync_interval = if resync_interval.is_zero() {
            DEFAULT_RESYNC_INTERVAL
        } else {
            resync_interval
        };
        Self {
            source,
            resync_interval,
            clock,
            sender,
            subscription: None,
            generation: 0,
        }
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn subscribe(&mut self, request: SubscribeObservedStatePayload) {
        self.stop();
        self.generation += 1;
        let generation = self.generation;
        let source = self.source.clone();
        let resync_interval = self.resync_interval;
        let clock = Arc::clone(&self.clock);
        let sender = self.sender.clone();
        let handle = tokio::spawn(async move {
            run_observed_stream(source, request, resync_interval, clock, generation, sender).await;
        });
        self.subscription = Some(handle.abort_handle());
    }

    fn stop(&mut self) {
        if let Some(subscription) = self.subscription.take() {
            subscription.abort();
        }
    }
}

/// What a new subscription sends before it starts forwarding live deltas.
enum InitialState {
    Snapshot(Box<ObservedState>),
    Replay {
        acked_revision: u64,
        deltas: Vec<ObservedDelta>,
    },
}

fn initial_state(
    tracker: &ObservedStateTracker,
    request: &SubscribeObservedStatePayload,
) -> InitialState {
    if let (Some(boot_text), Some(acked_revision)) = (request.boot_id(), request.acked_revision())
        && let Ok(boot_id) = BootId::parse(boot_text)
        && boot_id.as_str() == tracker.boot_id().as_str()
        && let Ok(deltas) = tracker.deltas_since(&boot_id, acked_revision)
    {
        return InitialState::Replay {
            acked_revision,
            deltas,
        };
    }
    InitialState::Snapshot(Box::new(tracker.snapshot()))
}

async fn send_state_message(
    sender: &mpsc::Sender<(u64, ControlMessage)>,
    generation: u64,
    message: Result<ControlMessage, ProtocolError>,
) -> bool {
    let message = match message {
        Ok(message) => message,
        Err(error) => {
            let Ok(fallback) = ControlMessage::new(
                ControlKind::Error,
                json!({ "code": "internal", "message": error.to_string() }),
            ) else {
                return false;
            };
            fallback
        }
    };
    sender.send((generation, message)).await.is_ok()
}

async fn run_observed_stream(
    source: ObservedStateSource,
    request: SubscribeObservedStatePayload,
    resync_interval: Duration,
    clock: Arc<dyn Clock>,
    generation: u64,
    sender: mpsc::Sender<(u64, ControlMessage)>,
) {
    let mut tracker_changes = source.subscribe();
    let mut tracker = source.current();
    let mut updates = tracker.subscribe();

    let mut last_sent = match initial_state(&tracker, &request) {
        InitialState::Snapshot(snapshot) => {
            let revision = snapshot.revision();
            let message = snapshot_control_for(tracker.boot_id(), &snapshot);
            if !send_state_message(&sender, generation, message).await {
                return;
            }
            revision
        }
        InitialState::Replay {
            acked_revision,
            deltas,
        } => {
            let mut last = acked_revision;
            for delta in &deltas {
                let message = delta_control(tracker.boot_id(), delta);
                if !send_state_message(&sender, generation, message).await {
                    return;
                }
                last = delta.revision();
            }
            last
        }
    };
    tracker.resync_sent(clock.now());

    let mut resync = tokio::time::interval(resync_interval);
    resync.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    resync.tick().await;

    loop {
        tokio::select! {
            changed = tracker_changes.changed() => {
                if changed.is_err() {
                    break;
                }
                tracker = source.current();
                updates = tracker.subscribe();
                let snapshot = tracker.snapshot();
                last_sent = snapshot.revision();
                let message = snapshot_control_for(tracker.boot_id(), &snapshot);
                if !send_state_message(&sender, generation, message).await {
                    break;
                }
                tracker.resync_sent(clock.now());
            }
            update = updates.recv() => {
                match update {
                    Ok(delta) => {
                        // A snapshot sent after the receiver was created may
                        // already include this revision.
                        if delta.revision() <= last_sent {
                            continue;
                        }
                        last_sent = delta.revision();
                        let message = delta_control(tracker.boot_id(), &delta);
                        if !send_state_message(&sender, generation, message).await {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let snapshot = tracker.snapshot();
                        last_sent = snapshot.revision();
                        let message = snapshot_control_for(tracker.boot_id(), &snapshot);
                        if !send_state_message(&sender, generation, message).await {
                            break;
                        }
                        tracker.resync_sent(clock.now());
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        if tracker_changes.changed().await.is_err() {
                            break;
                        }
                        tracker = source.current();
                        updates = tracker.subscribe();
                        let snapshot = tracker.snapshot();
                        last_sent = snapshot.revision();
                        let message = snapshot_control_for(tracker.boot_id(), &snapshot);
                        if !send_state_message(&sender, generation, message).await {
                            break;
                        }
                        tracker.resync_sent(clock.now());
                    }
                }
            }
            _ = resync.tick() => {
                let now = clock.now();
                if tracker.resync_due(now) {
                    let snapshot = tracker.snapshot();
                    last_sent = snapshot.revision();
                    let message = snapshot_control_for(tracker.boot_id(), &snapshot);
                    if !send_state_message(&sender, generation, message).await {
                        break;
                    }
                    tracker.resync_sent(now);
                }
            }
        }
    }
}
