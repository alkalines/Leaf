//! Client-side envelope session over the `NodeAgent.Envelope` stream.

use std::pin::Pin;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use domain_nodes::{ConfigApplyReport, DesiredNodeConfig};
use futures::{Stream, StreamExt};
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_client::NodeAgentClient;
use node_protocol::config::ApplyConfigResultPayload;
use node_protocol::observed_state::{
    PullStateSnapshotPayload, StateAckPayload, StateDeltaPayload, StateSnapshotPayload,
    SubscribeObservedStatePayload,
};
use node_protocol::tunnel::{
    TunnelClosePayload, TunnelInstanceRef, TunnelKind, TunnelOpenPayload, TunnelOpenedPayload,
    TunnelRejectedPayload,
};
use node_protocol::{
    BinaryFrame, ControlKind, ControlMessage, ProtocolError, ProtocolMessage, ProtocolSession,
};
use node_transport::ExporterBinding;
use pq_envelope::{HandshakeReply, InitiatorPending, NodePublicKey, begin_handshake};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::Channel;

/// How many outbound envelope frames may queue before a send waits.
const OUTBOUND_CAPACITY: usize = 16;

type IncomingFrames = Pin<Box<dyn Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send>>;

/// One message read from an observed-state stream.
#[derive(Debug, Clone, PartialEq)]
pub enum ObservedStateEvent {
    /// A full observed-state snapshot.
    Snapshot(StateSnapshotPayload),
    /// One ordered observed-state delta.
    Delta(StateDeltaPayload),
    /// Another control message, such as a tunnel lifecycle message.
    Control(ControlMessage),
    /// A bounded binary frame.
    Binary(BinaryFrame),
}

/// One panel-side envelope session on the node port.
///
/// The client completes the ML-KEM-768 handshake bound to the TLS exporter of
/// the connection behind `client`, then seals and opens every control message
/// and binary frame. Dropping the value closes the stream.
pub struct EnvelopeClient {
    sender: EnvelopeSender,
    receiver: EnvelopeReceiver,
}

/// The sending half of an envelope session.
///
/// Sealing and sending are independent of receiving, so a tunnel stream can
/// write while another task waits for node output.
pub(crate) struct EnvelopeSender {
    outgoing: mpsc::Sender<v1::EnvelopeFrame>,
    session: Arc<StdMutex<ProtocolSession>>,
}

/// The receiving half of an envelope session.
pub(crate) struct EnvelopeReceiver {
    incoming: IncomingFrames,
    session: Arc<StdMutex<ProtocolSession>>,
}

impl EnvelopeSender {
    /// Seal and send one typed control message.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the message exceeds the control
    /// bound, sealing fails, or the stream is closed.
    pub(crate) async fn send_control(&self, message: &ControlMessage) -> Result<(), DomainError> {
        let record = {
            let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            session
                .seal_control(message, None)
                .map_err(|error| protocol_error(&error))?
        };
        send_record(&self.outgoing, record).await
    }

    /// Seal and send one bounded binary frame.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when sealing fails or the stream is
    /// closed.
    pub(crate) async fn send_binary(&self, frame: &BinaryFrame) -> Result<(), DomainError> {
        let record = {
            let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            session
                .seal_binary(frame, None)
                .map_err(|error| protocol_error(&error))?
        };
        send_record(&self.outgoing, record).await
    }

    /// Seal and send one tunnel chunk for `stream_id`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed or oversized frame
    /// and [`DomainError::Unavailable`] when the envelope fails.
    pub(crate) async fn send_tunnel_frame(
        &self,
        stream_id: u32,
        sequence: u64,
        data: Vec<u8>,
        end: bool,
    ) -> Result<(), DomainError> {
        let frame = BinaryFrame::new(stream_id, sequence, end, data)
            .map_err(|error| request_error("frame", &error))?;
        self.send_binary(&frame).await
    }

    /// Ask the node to close one tunnel stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero stream id and
    /// [`DomainError::Unavailable`] when the envelope fails.
    pub(crate) async fn close_tunnel(&self, stream_id: u32) -> Result<(), DomainError> {
        let payload = TunnelClosePayload::panel(stream_id)
            .map_err(|error| request_error("tunnel", &error))?;
        let message = ControlMessage::from_payload(ControlKind::TunnelClose, &payload)
            .map_err(|error| request_error("tunnel", &error))?;
        self.send_control(&message).await
    }
}

impl EnvelopeReceiver {
    /// Read the next message from the node.
    ///
    /// Returns `Ok(None)` when the node ends the stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the stream fails or a record
    /// does not authenticate or decode.
    pub(crate) async fn recv(&mut self) -> Result<Option<ProtocolMessage>, DomainError> {
        let frame = match self.incoming.next().await {
            Some(Ok(frame)) => frame,
            Some(Err(status)) => return Err(envelope_status(&status)),
            None => return Ok(None),
        };
        let Some(v1::envelope_frame::Payload::Record(record)) = frame.payload else {
            return Err(DomainError::unavailable(
                "the node sent an unexpected envelope frame",
            ));
        };
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        session
            .open(&record)
            .map(Some)
            .map_err(|error| protocol_error(&error))
    }
}

impl EnvelopeClient {
    /// Open an envelope on `client`, binding the handshake to `exporter` and the
    /// node's static `public_key`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the handshake cannot start, the
    /// node refuses the stream, or the reply is missing or malformed.
    pub(crate) async fn open(
        mut client: NodeAgentClient<Channel>,
        exporter: &ExporterBinding,
        public_key: &NodePublicKey,
    ) -> Result<Self, DomainError> {
        let (outgoing, outgoing_rx) = mpsc::channel(OUTBOUND_CAPACITY);
        let pending = send_init(&outgoing, exporter, public_key).await?;
        let incoming = client
            .envelope(ReceiverStream::new(outgoing_rx))
            .await
            .map_err(|status| envelope_status(&status))?
            .into_inner();
        finish_handshake(outgoing, Box::pin(incoming), pending, exporter).await
    }

    /// Open an envelope over an in-memory frame pair, for tests that drive a
    /// fake node without a socket.
    #[cfg(test)]
    pub(crate) async fn open_over_stream(
        outgoing: mpsc::Sender<v1::EnvelopeFrame>,
        incoming: impl Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + 'static,
        exporter: &ExporterBinding,
        public_key: &NodePublicKey,
    ) -> Result<Self, DomainError> {
        let pending = send_init(&outgoing, exporter, public_key).await?;
        finish_handshake(outgoing, Box::pin(incoming), pending, exporter).await
    }

    /// Split the envelope into independently usable send and receive halves.
    pub(crate) fn split(self) -> (EnvelopeSender, EnvelopeReceiver) {
        (self.sender, self.receiver)
    }

    /// Seal and send one typed control message.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the message exceeds the control
    /// bound, sealing fails, or the stream is closed.
    pub async fn send_control(&self, message: &ControlMessage) -> Result<(), DomainError> {
        self.sender.send_control(message).await
    }

    /// Seal and send one bounded binary frame.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when sealing fails or the stream is
    /// closed.
    pub async fn send_binary(&self, frame: &BinaryFrame) -> Result<(), DomainError> {
        self.sender.send_binary(frame).await
    }

    /// Ask the node to open one scoped tunnel stream and await its answer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the request fields are invalid,
    /// [`DomainError::Forbidden`] when the node refuses the capability,
    /// [`DomainError::NotFound`] for an unknown stream,
    /// [`DomainError::TooManyRequests`] when a stream limit is reached, and
    /// [`DomainError::Unavailable`] when the attachment is missing or the
    /// envelope fails.
    pub async fn open_tunnel(
        &mut self,
        stream_id: u32,
        kind: TunnelKind,
        capability_token: &str,
        instance: Option<TunnelInstanceRef>,
        resource: Option<&str>,
        size: Option<u64>,
    ) -> Result<(), DomainError> {
        let payload =
            tunnel_open_payload(stream_id, kind, capability_token, instance, resource, size)?;
        let message = ControlMessage::from_payload(ControlKind::TunnelOpen, &payload)
            .map_err(|error| request_error("tunnel", &error))?;
        self.sender.send_control(&message).await?;
        let response = self.receiver.recv().await?.ok_or_else(|| {
            DomainError::unavailable("the node closed the envelope before answering")
        })?;
        match response {
            ProtocolMessage::Control(control) if control.kind() == ControlKind::TunnelOpened => {
                let opened = control
                    .payload_as::<TunnelOpenedPayload>()
                    .map_err(|error| request_error("tunnel", &error))?;
                if opened.stream_id() == stream_id {
                    Ok(())
                } else {
                    Err(DomainError::unavailable(format!(
                        "the node opened stream {} instead of {stream_id}",
                        opened.stream_id()
                    )))
                }
            }
            ProtocolMessage::Control(control) if control.kind() == ControlKind::TunnelRejected => {
                let rejected = control
                    .payload_as::<TunnelRejectedPayload>()
                    .map_err(|error| request_error("tunnel", &error))?;
                if rejected.stream_id() == stream_id {
                    Err(rejection_error(rejected.code(), rejected.message()))
                } else {
                    Err(DomainError::unavailable(format!(
                        "the node rejected stream {} instead of {stream_id}",
                        rejected.stream_id()
                    )))
                }
            }
            ProtocolMessage::Control(control) if control.kind() == ControlKind::Error => {
                let (code, message) = error_payload(&control);
                Err(rejection_error(code, message))
            }
            other => Err(DomainError::unavailable(format!(
                "the node answered the tunnel open with {}",
                describe_message(&other)
            ))),
        }
    }

    /// Seal and send one tunnel chunk for `stream_id`, refusing an empty
    /// non-terminal frame, a zero stream id, or a payload above the chunk
    /// bound before it reaches the wire.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed or oversized frame
    /// and [`DomainError::Unavailable`] when the envelope fails.
    pub async fn send_tunnel_frame(
        &self,
        stream_id: u32,
        sequence: u64,
        data: Vec<u8>,
        end: bool,
    ) -> Result<(), DomainError> {
        self.sender
            .send_tunnel_frame(stream_id, sequence, data, end)
            .await
    }

    /// Ask the node to close one tunnel stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero stream id and
    /// [`DomainError::Unavailable`] when the envelope fails.
    pub async fn close_tunnel(&self, stream_id: u32) -> Result<(), DomainError> {
        self.sender.close_tunnel(stream_id).await
    }

    /// Start or replace the node's observed-state stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank boot id and
    /// [`DomainError::Unavailable`] when the envelope fails.
    pub async fn subscribe_observed_state(
        &self,
        boot_id: Option<&str>,
        acked_revision: Option<u64>,
    ) -> Result<(), DomainError> {
        let payload = SubscribeObservedStatePayload::new(boot_id, acked_revision)
            .map_err(|error| request_error("observed_state", &error))?;
        let message = ControlMessage::from_payload(ControlKind::SubscribeObservedState, &payload)
            .map_err(|error| request_error("observed_state", &error))?;
        self.sender.send_control(&message).await
    }

    /// Acknowledge the observed-state revision the panel persisted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank boot id and
    /// [`DomainError::Unavailable`] when the envelope fails.
    pub async fn ack_observed_state(
        &self,
        boot_id: &str,
        revision: u64,
    ) -> Result<(), DomainError> {
        let payload = StateAckPayload::new(boot_id, revision)
            .map_err(|error| request_error("observed_state", &error))?;
        let message = ControlMessage::from_payload(ControlKind::StateAck, &payload)
            .map_err(|error| request_error("observed_state", &error))?;
        self.sender.send_control(&message).await
    }

    /// Request and await one full observed-state snapshot outside the stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the envelope fails or the
    /// node answers with anything other than a snapshot.
    pub async fn pull_state_snapshot(&mut self) -> Result<StateSnapshotPayload, DomainError> {
        let payload = PullStateSnapshotPayload::new();
        let message = ControlMessage::from_payload(ControlKind::PullStateSnapshot, &payload)
            .map_err(|error| request_error("observed_state", &error))?;
        self.sender.send_control(&message).await?;
        let response = self.receiver.recv().await?.ok_or_else(|| {
            DomainError::unavailable("the node closed the envelope before answering")
        })?;
        match response {
            ProtocolMessage::Control(control) if control.kind() == ControlKind::StateSnapshot => {
                control
                    .payload_as::<StateSnapshotPayload>()
                    .map_err(|error| request_error("observed_state", &error))
            }
            ProtocolMessage::Control(control) if control.kind() == ControlKind::Error => {
                let (code, message) = error_payload(&control);
                Err(rejection_error(code, message))
            }
            other => Err(DomainError::unavailable(format!(
                "the node answered the snapshot pull with {}",
                describe_message(&other)
            ))),
        }
    }

    /// Push a desired configuration revision and return the node's structured
    /// apply report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document cannot be encoded
    /// and [`DomainError::Unavailable`] when the envelope fails, the node
    /// closes the stream, or it answers with an error control or another
    /// message.
    pub async fn apply_config(
        &mut self,
        desired: &DesiredNodeConfig,
    ) -> Result<ConfigApplyReport, DomainError> {
        let payload = crate::config::apply_config_payload(desired)?;
        let message = ControlMessage::from_payload(ControlKind::ApplyConfig, &payload)
            .map_err(|error| request_error("config", &error))?;
        self.sender.send_control(&message).await?;
        let response = self.receiver.recv().await?.ok_or_else(|| {
            DomainError::unavailable("the node closed the envelope before answering")
        })?;
        match response {
            ProtocolMessage::Control(control)
                if control.kind() == ControlKind::ApplyConfigResult =>
            {
                let payload = control
                    .payload_as::<ApplyConfigResultPayload>()
                    .map_err(|error| request_error("config", &error))?;
                Ok(crate::config::config_apply_report(&payload))
            }
            ProtocolMessage::Control(control) if control.kind() == ControlKind::Error => {
                let (code, message) = error_payload(&control);
                Err(rejection_error(code, message))
            }
            other => Err(DomainError::unavailable(format!(
                "the node answered the config apply with {}",
                describe_message(&other)
            ))),
        }
    }

    /// Read the next observed-state event, mapping snapshots and deltas to
    /// typed values and other messages to their protocol form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the envelope fails, the node
    /// sends an error control, or a payload does not decode.
    pub async fn recv_observed_state(&mut self) -> Result<Option<ObservedStateEvent>, DomainError> {
        let Some(message) = self.receiver.recv().await? else {
            return Ok(None);
        };
        match message {
            ProtocolMessage::Control(control) => match control.kind() {
                ControlKind::StateSnapshot => control
                    .payload_as::<StateSnapshotPayload>()
                    .map(|payload| Some(ObservedStateEvent::Snapshot(payload)))
                    .map_err(|error| request_error("observed_state", &error)),
                ControlKind::StateDelta => control
                    .payload_as::<StateDeltaPayload>()
                    .map(|payload| Some(ObservedStateEvent::Delta(payload)))
                    .map_err(|error| request_error("observed_state", &error)),
                ControlKind::Error => {
                    let (code, message) = error_payload(&control);
                    Err(rejection_error(code, message))
                }
                _ => Ok(Some(ObservedStateEvent::Control(control))),
            },
            ProtocolMessage::Binary(frame) => Ok(Some(ObservedStateEvent::Binary(frame))),
        }
    }

    /// Read the next message from the node.
    ///
    /// Returns `Ok(None)` when the node ends the stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the stream fails or a record
    /// does not authenticate or decode.
    pub async fn recv(&mut self) -> Result<Option<ProtocolMessage>, DomainError> {
        self.receiver.recv().await
    }
}

async fn send_record(
    outgoing: &mpsc::Sender<v1::EnvelopeFrame>,
    record: Vec<u8>,
) -> Result<(), DomainError> {
    let frame = v1::EnvelopeFrame {
        payload: Some(v1::envelope_frame::Payload::Record(record)),
    };
    outgoing
        .send(frame)
        .await
        .map_err(|_| DomainError::unavailable("the envelope stream is closed"))
}

async fn send_init(
    outgoing: &mpsc::Sender<v1::EnvelopeFrame>,
    exporter: &ExporterBinding,
    public_key: &NodePublicKey,
) -> Result<InitiatorPending, DomainError> {
    let (init, pending) = begin_handshake(public_key, &exporter.bytes)
        .map_err(|error| DomainError::unavailable(format!("node envelope: {error}")))?;
    let init_frame = v1::EnvelopeFrame {
        payload: Some(v1::envelope_frame::Payload::HandshakeInit(
            v1::EnvelopeHandshakeInit {
                ephemeral_public: init.ephemeral_public,
                static_ciphertext: init.static_ciphertext,
            },
        )),
    };
    outgoing
        .send(init_frame)
        .await
        .map_err(|_| DomainError::unavailable("the envelope closed before the handshake"))?;
    Ok(pending)
}

async fn finish_handshake(
    outgoing: mpsc::Sender<v1::EnvelopeFrame>,
    mut incoming: IncomingFrames,
    pending: InitiatorPending,
    exporter: &ExporterBinding,
) -> Result<EnvelopeClient, DomainError> {
    let reply = incoming
        .next()
        .await
        .transpose()
        .map_err(|status| envelope_status(&status))?
        .ok_or_else(|| DomainError::unavailable("the node closed the envelope before replying"))?;
    let Some(v1::envelope_frame::Payload::HandshakeReply(reply)) = reply.payload else {
        return Err(DomainError::unavailable(
            "the node did not answer with a handshake reply",
        ));
    };
    let session = pending
        .finish(
            &HandshakeReply {
                ephemeral_ciphertext: reply.ephemeral_ciphertext,
            },
            &exporter.bytes,
        )
        .map_err(|error| DomainError::unavailable(format!("node envelope: {error}")))?;
    let session = Arc::new(StdMutex::new(ProtocolSession::new(session)));
    Ok(EnvelopeClient {
        sender: EnvelopeSender {
            outgoing,
            session: Arc::clone(&session),
        },
        receiver: EnvelopeReceiver { incoming, session },
    })
}

fn tunnel_open_payload(
    stream_id: u32,
    kind: TunnelKind,
    capability_token: &str,
    instance: Option<TunnelInstanceRef>,
    resource: Option<&str>,
    size: Option<u64>,
) -> Result<TunnelOpenPayload, DomainError> {
    let mut payload = TunnelOpenPayload::new(stream_id, kind, capability_token)
        .map_err(|error| request_error("tunnel", &error))?;
    if let Some(instance) = instance {
        payload = payload.with_instance(instance);
    }
    if let Some(resource) = resource {
        payload = payload
            .with_resource(resource)
            .map_err(|error| request_error("tunnel", &error))?;
    }
    if let Some(size) = size {
        payload = payload.with_size(size);
    }
    Ok(payload)
}

fn request_error(field: &'static str, error: &ProtocolError) -> DomainError {
    match error {
        ProtocolError::Malformed(reason) => DomainError::validation(field, reason.clone()),
        ProtocolError::Oversized { len, max } => {
            DomainError::validation(field, format!("{len} bytes exceeds the {max}-byte bound"))
        }
        other => DomainError::unavailable(format!("node protocol: {other}")),
    }
}

pub(crate) fn rejection_error(code: &str, message: &str) -> DomainError {
    match code {
        "unauthorized" | "wrong_kind" | "file_forbidden" => DomainError::Forbidden,
        "unknown_stream" => DomainError::not_found("tunnel stream"),
        "limit_exceeded" => DomainError::TooManyRequests(message.to_owned()),
        "attachment_unavailable" => {
            DomainError::unavailable(format!("tunnel attachment: {message}"))
        }
        "timed_out" => DomainError::unavailable(format!("tunnel stream timed out: {message}")),
        "closed" => DomainError::unavailable(format!("tunnel stream closed: {message}")),
        "file_not_found" => DomainError::not_found("file"),
        "invalid_path" => DomainError::validation("path", message.to_owned()),
        "too_large" | "invalid_file_request" => DomainError::validation("file", message.to_owned()),
        "conflict" => DomainError::conflict(message.to_owned()),
        "unsupported" => DomainError::unsupported(message.to_owned()),
        _ => DomainError::unavailable(message.to_owned()),
    }
}
pub(crate) fn error_payload(control: &ControlMessage) -> (&str, &str) {
    let code = control
        .payload()
        .get("code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let message = control
        .payload()
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    (code, message)
}

fn describe_message(message: &ProtocolMessage) -> String {
    match message {
        ProtocolMessage::Control(control) => {
            format!("control `{}`", control.kind().as_str())
        }
        ProtocolMessage::Binary(frame) => {
            format!("a binary frame for stream {}", frame.stream_id())
        }
    }
}

fn protocol_error(error: &ProtocolError) -> DomainError {
    DomainError::unavailable(format!("node envelope: {error}"))
}

fn envelope_status(status: &tonic::Status) -> DomainError {
    DomainError::unavailable(status.message().to_owned())
}

#[cfg(test)]
mod tests;
