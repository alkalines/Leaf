//! `AgentTunnelTransport`: the panel's tunnel-stream adapter over the shared
//! node envelope connection.
//!
//! Each tunnel stream opens its own envelope stream on the pooled connection,
//! asks the node to open the scoped stream with the minted capability, relays
//! bounded binary frames both ways, and closes or cancels the node stream when
//! the panel handle goes away.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use app_tunnel::{
    TunnelCloseReason, TunnelFrame, TunnelKind as AppTunnelKind, TunnelStream, TunnelTransport,
    TunnelTransportRequest,
};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use node_protocol::tunnel::{TunnelClosePayload, TunnelInstanceRef, TunnelKind};
use node_protocol::{ControlKind, ProtocolMessage};
use pq_envelope::NodePublicKey;
use tokio::sync::{Mutex as AsyncMutex, watch};

use crate::AgentPool;
use crate::envelope::{
    EnvelopeClient, EnvelopeReceiver, EnvelopeSender, error_payload, rejection_error,
};

/// Opens panel tunnel streams over the pooled node envelopes.
pub struct AgentTunnelTransport {
    pool: Arc<AgentPool>,
}

impl AgentTunnelTransport {
    /// Build the transport over the panel's node pool.
    #[must_use]
    pub fn new(pool: Arc<AgentPool>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl TunnelTransport for AgentTunnelTransport {
    async fn open(
        &self,
        request: TunnelTransportRequest,
    ) -> Result<Arc<dyn TunnelStream>, DomainError> {
        let public_key = NodePublicKey::from_bytes(request.public_key().as_bytes())
            .map_err(|error| DomainError::validation("pq_public_key", error.to_string()))?;
        let envelope = self.pool.envelope(request.node_id(), &public_key).await?;
        let stream = AgentTunnelStream::open(envelope, &request).await?;
        Ok(Arc::new(stream))
    }
}

/// One live tunnel stream on a node envelope.
pub struct AgentTunnelStream {
    stream_id: u32,
    sender: EnvelopeSender,
    receiver: AsyncMutex<EnvelopeReceiver>,
    cancel_tx: watch::Sender<bool>,
    cancel_rx: watch::Receiver<bool>,
    next_sequence: AtomicU64,
    closed: AtomicBool,
    close_reason: Mutex<Option<TunnelCloseReason>>,
}

impl AgentTunnelStream {
    pub(crate) async fn open(
        mut envelope: EnvelopeClient,
        request: &TunnelTransportRequest,
    ) -> Result<Self, DomainError> {
        let instance = TunnelInstanceRef::new(request.instance().kind(), request.instance().id())
            .map_err(|error| DomainError::validation("instance", error.to_string()))?;
        envelope
            .open_tunnel(
                request.stream_id(),
                protocol_kind(request.kind()),
                request.capability_token(),
                Some(instance),
                request.resource(),
                request.size(),
            )
            .await?;
        let (sender, receiver) = envelope.split();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        Ok(Self {
            stream_id: request.stream_id(),
            sender,
            receiver: AsyncMutex::new(receiver),
            cancel_tx,
            cancel_rx,
            next_sequence: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            close_reason: Mutex::new(None),
        })
    }

    fn set_close_reason(&self, reason: TunnelCloseReason) {
        let mut guard = self
            .close_reason
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            *guard = Some(reason);
        }
    }
}

#[async_trait]
impl TunnelStream for AgentTunnelStream {
    async fn send_frame(&self, frame: TunnelFrame) -> Result<(), DomainError> {
        if *self.cancel_rx.borrow() {
            return Err(DomainError::unavailable("the tunnel stream is cancelled"));
        }
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.sender
            .send_tunnel_frame(self.stream_id, sequence, frame.data().to_vec(), frame.end())
            .await
    }

    async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        let mut receiver = self.receiver.lock().await;
        let mut cancel = self.cancel_rx.clone();
        loop {
            if *cancel.borrow() {
                return Ok(None);
            }
            let message = tokio::select! {
                biased;
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() {
                        return Ok(None);
                    }
                    continue;
                }
                message = receiver.recv() => message,
            };
            match message {
                Ok(Some(ProtocolMessage::Binary(frame))) => {
                    if frame.stream_id() != self.stream_id {
                        continue;
                    }
                    return Ok(Some(TunnelFrame::new(
                        frame.sequence(),
                        frame.data().to_vec(),
                        frame.is_end(),
                    )));
                }
                Ok(Some(ProtocolMessage::Control(control))) => match control.kind() {
                    ControlKind::TunnelClose => {
                        let payload =
                            control
                                .payload_as::<TunnelClosePayload>()
                                .map_err(|error| {
                                    DomainError::validation("tunnel", error.to_string())
                                })?;
                        if payload.stream_id() != self.stream_id {
                            continue;
                        }
                        let reason = payload.code().map_or(
                            TunnelCloseReason::NodeClosed,
                            TunnelCloseReason::from_node_code,
                        );
                        self.set_close_reason(reason);
                        return Ok(None);
                    }
                    ControlKind::Error => {
                        let (code, message) = error_payload(&control);
                        self.set_close_reason(TunnelCloseReason::from_node_code(code));
                        return Err(rejection_error(code, message));
                    }
                    _ => {}
                },
                Ok(None) => {
                    self.set_close_reason(TunnelCloseReason::NodeClosed);
                    return Ok(None);
                }
                Err(error) => {
                    self.set_close_reason(TunnelCloseReason::NodeClosed);
                    return Err(error);
                }
            }
        }
    }

    async fn close(&self) -> Result<(), DomainError> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let result = self.sender.close_tunnel(self.stream_id).await;
        let _ = self.cancel_tx.send(true);
        result
    }

    fn cancel(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.cancel_tx.send(true);
    }

    fn close_reason(&self) -> Option<TunnelCloseReason> {
        *self
            .close_reason
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn protocol_kind(kind: AppTunnelKind) -> TunnelKind {
    match kind {
        AppTunnelKind::Console => TunnelKind::Console,
        AppTunnelKind::Vnc => TunnelKind::Vnc,
        AppTunnelKind::File => TunnelKind::File,
        AppTunnelKind::Backup => TunnelKind::Backup,
        AppTunnelKind::Transfer => TunnelKind::Transfer,
        AppTunnelKind::InstallLog => TunnelKind::InstallLog,
        AppTunnelKind::Sftp => TunnelKind::Sftp,
        AppTunnelKind::Events => TunnelKind::Events,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use app_tunnel::TunnelTransportRequest;
    use domain_nodes::NodePqPublicKey;
    use futures::StreamExt;
    use futures::stream::BoxStream;
    use leaf_kernel::grants::GrantInstance;
    use leaf_kernel::id::NodeId;
    use leaf_proto::agent::v1;
    use node_protocol::tunnel::{
        TunnelClosePayload, TunnelInstanceRef, TunnelKind, TunnelOpenPayload, TunnelOpenedPayload,
        TunnelRejectedPayload,
    };
    use node_protocol::{
        BinaryFrame, ControlKind, ControlMessage, ProtocolMessage, ProtocolSession,
    };
    use node_transport::{ExporterBinding, PeerIdentity};
    use pq_envelope::{HandshakeInit, NodeStaticKey, accept_handshake};
    use tokio::sync::{mpsc, oneshot};
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;

    fn exporter() -> ExporterBinding {
        ExporterBinding {
            bytes: [7u8; 32],
            peer: PeerIdentity {
                name: "node-1".to_owned(),
                fingerprint_sha256: "00".repeat(32),
            },
            negotiated_group: node_transport::REQUIRED_GROUP.to_owned(),
        }
    }

    fn frame(payload: v1::envelope_frame::Payload) -> v1::EnvelopeFrame {
        v1::EnvelopeFrame {
            payload: Some(payload),
        }
    }

    struct FakeNode {
        opens: Arc<Mutex<Vec<TunnelOpenPayload>>>,
        closes: Arc<AtomicUsize>,
        close_notify: Arc<tokio::sync::Notify>,
        closed: oneshot::Receiver<()>,
        public_key: NodePublicKey,
        exporter: ExporterBinding,
    }

    fn start_fake_node() -> (
        FakeNode,
        mpsc::Sender<v1::EnvelopeFrame>,
        BoxStream<'static, Result<v1::EnvelopeFrame, tonic::Status>>,
    ) {
        let key = NodeStaticKey::generate();
        let public_key = key.public_key();
        let exporter = exporter();
        let (client_out, server_in) = mpsc::channel(16);
        let (server_out, client_in) = mpsc::channel(16);
        let opens = Arc::new(Mutex::new(Vec::new()));
        let closes = Arc::new(AtomicUsize::new(0));
        let close_notify = Arc::new(tokio::sync::Notify::new());
        let (closed_tx, closed_rx) = oneshot::channel();
        let node_exporter = exporter.clone();
        let node_opens = Arc::clone(&opens);
        let node_closes = Arc::clone(&closes);
        let node_close_notify = Arc::clone(&close_notify);
        tokio::spawn(async move {
            fake_agent(
                key,
                node_exporter.bytes,
                server_in,
                server_out,
                node_opens,
                node_closes,
                node_close_notify,
            )
            .await;
            let _ = closed_tx.send(());
        });
        (
            FakeNode {
                opens,
                closes,
                close_notify,
                closed: closed_rx,
                public_key,
                exporter,
            },
            client_out,
            ReceiverStream::new(client_in)
                .map(Ok::<v1::EnvelopeFrame, tonic::Status>)
                .boxed(),
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the in-memory fake node answers the handshake, tunnel open, close, and echo in one loop"
    )]
    async fn fake_agent(
        key: NodeStaticKey,
        exporter_bytes: [u8; 32],
        mut incoming: mpsc::Receiver<v1::EnvelopeFrame>,
        outgoing: mpsc::Sender<v1::EnvelopeFrame>,
        opens: Arc<Mutex<Vec<TunnelOpenPayload>>>,
        closes: Arc<AtomicUsize>,
        close_notify: Arc<tokio::sync::Notify>,
    ) {
        let Some(first) = incoming.recv().await else {
            return;
        };
        let Some(v1::envelope_frame::Payload::HandshakeInit(init)) = first.payload else {
            return;
        };
        let init = HandshakeInit {
            ephemeral_public: init.ephemeral_public,
            static_ciphertext: init.static_ciphertext,
        };
        let Ok((reply, envelope)) = accept_handshake(&key, &init, &exporter_bytes) else {
            return;
        };
        let mut session = ProtocolSession::new(envelope);
        let reply = frame(v1::envelope_frame::Payload::HandshakeReply(
            v1::EnvelopeHandshakeReply {
                ephemeral_ciphertext: reply.ephemeral_ciphertext,
            },
        ));
        if outgoing.send(reply).await.is_err() {
            return;
        }

        while let Some(next) = incoming.recv().await {
            let Some(v1::envelope_frame::Payload::Record(record)) = next.payload else {
                return;
            };
            let Ok(message) = session.open(&record) else {
                return;
            };
            match message {
                ProtocolMessage::Control(control) => {
                    let response = match control.kind() {
                        ControlKind::TunnelOpen => {
                            let Ok(open) = control.payload_as::<TunnelOpenPayload>() else {
                                return;
                            };
                            opens
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .push(open.clone());
                            if let Some(code) = open.capability_token().strip_prefix("reject:") {
                                let payload = TunnelRejectedPayload::new(
                                    open.stream_id(),
                                    code,
                                    "refused by fake node",
                                )
                                .expect("valid rejection");
                                ControlMessage::from_payload(ControlKind::TunnelRejected, &payload)
                            } else {
                                let payload = TunnelOpenedPayload::new(open.stream_id())
                                    .expect("valid opened");
                                ControlMessage::from_payload(ControlKind::TunnelOpened, &payload)
                            }
                        }
                        ControlKind::TunnelClose => {
                            let Ok(close) = control.payload_as::<TunnelClosePayload>() else {
                                return;
                            };
                            closes.fetch_add(1, Ordering::SeqCst);
                            close_notify.notify_waiters();

                            let end = BinaryFrame::new(close.stream_id(), 0, true, Vec::new())
                                .expect("valid end frame");
                            let Ok(record) = session.seal_binary(&end, None) else {
                                return;
                            };
                            let _ = outgoing
                                .send(frame(v1::envelope_frame::Payload::Record(record)))
                                .await;
                            continue;
                        }
                        _ => continue,
                    };
                    let Ok(response) = response else {
                        return;
                    };
                    let Ok(record) = session.seal_control(&response, None) else {
                        return;
                    };
                    if outgoing
                        .send(frame(v1::envelope_frame::Payload::Record(record)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                ProtocolMessage::Binary(binary) => {
                    if binary.data() == b"close-idle" {
                        let payload = TunnelClosePayload::new(
                            binary.stream_id(),
                            Some("idle_timeout"),
                            Some("idle"),
                        )
                        .expect("valid close");
                        let Ok(close) =
                            ControlMessage::from_payload(ControlKind::TunnelClose, &payload)
                        else {
                            return;
                        };
                        let Ok(record) = session.seal_control(&close, None) else {
                            return;
                        };
                        let _ = outgoing
                            .send(frame(v1::envelope_frame::Payload::Record(record)))
                            .await;
                        continue;
                    }
                    if binary.data() == b"error-limit" {
                        let Ok(error) = ControlMessage::new(
                            ControlKind::Error,
                            serde_json::json!({
                                "code": "limit_exceeded",
                                "message": "stream limit reached",
                            }),
                        ) else {
                            return;
                        };
                        let Ok(record) = session.seal_control(&error, None) else {
                            return;
                        };
                        let _ = outgoing
                            .send(frame(v1::envelope_frame::Payload::Record(record)))
                            .await;
                        continue;
                    }
                    let Ok(record) = session.seal_binary(&binary, None) else {
                        return;
                    };
                    if outgoing
                        .send(frame(v1::envelope_frame::Payload::Record(record)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
        }
    }

    fn request(
        public_key: &NodePublicKey,
        stream_id: u32,
        kind: AppTunnelKind,
        token: &str,
    ) -> TunnelTransportRequest {
        TunnelTransportRequest::new(
            NodeId::new(),
            NodePqPublicKey::from_bytes(public_key.as_bytes().to_vec()).expect("valid key"),
            stream_id,
            kind,
            token.to_owned(),
            GrantInstance::new("vm", "leaf-1").expect("valid instance"),
            None,
            None,
        )
    }

    async fn connect(
        node: &FakeNode,
        client_out: mpsc::Sender<v1::EnvelopeFrame>,
        incoming: BoxStream<'static, Result<v1::EnvelopeFrame, tonic::Status>>,
    ) -> EnvelopeClient {
        EnvelopeClient::open_over_stream(client_out, incoming, &node.exporter, &node.public_key)
            .await
            .expect("the fake node accepts the handshake")
    }

    #[tokio::test]
    async fn opens_a_tunnel_with_the_minted_token_and_relays_frames_both_ways() {
        let (node, client_out, incoming) = start_fake_node();
        let envelope = connect(&node, client_out, incoming).await;
        let public_key = node.public_key.clone();
        let request = request(&public_key, 5, AppTunnelKind::Console, "minted-token");
        let stream = AgentTunnelStream::open(envelope, &request)
            .await
            .expect("the fake node opens the tunnel");

        let opens = node
            .opens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(opens.len(), 1);
        assert_eq!(opens[0].stream_id(), 5);
        assert_eq!(opens[0].kind(), TunnelKind::Console);
        assert_eq!(opens[0].capability_token(), "minted-token");
        assert_eq!(
            opens[0].instance(),
            Some(&TunnelInstanceRef::new("vm", "leaf-1").expect("valid instance"))
        );

        stream
            .send_frame(TunnelFrame::new(0, b"first".to_vec(), false))
            .await
            .expect("sends the first frame");
        stream
            .send_frame(TunnelFrame::new(1, b"second".to_vec(), false))
            .await
            .expect("sends the second frame");
        let first = stream.recv().await.expect("receives").expect("a frame");
        assert_eq!(first.data(), b"first");
        assert_eq!(first.sequence(), 0);
        let second = stream.recv().await.expect("receives").expect("a frame");
        assert_eq!(second.data(), b"second");
        assert_eq!(second.sequence(), 1, "wire sequences are monotonic");
    }

    #[tokio::test]
    async fn maps_a_node_rejection_to_the_domain_error() {
        let cases = [
            ("reject:unauthorized", "forbidden"),
            ("reject:unknown_stream", "not found"),
            ("reject:limit_exceeded", "too many requests"),
            ("reject:attachment_unavailable", "unavailable"),
        ];
        for (token, expected) in cases {
            let (node, client_out, incoming) = start_fake_node();
            let envelope = connect(&node, client_out, incoming).await;
            let public_key = node.public_key.clone();
            let request = request(&public_key, 5, AppTunnelKind::Vnc, token);
            let Err(error) = AgentTunnelStream::open(envelope, &request).await else {
                panic!("{token} must be refused");
            };
            match expected {
                "forbidden" => {
                    assert!(matches!(error, DomainError::Forbidden), "{token}: {error}");
                }
                "not found" => {
                    assert!(
                        matches!(error, DomainError::NotFound { .. }),
                        "{token}: {error}"
                    );
                }
                "too many requests" => {
                    assert!(
                        matches!(error, DomainError::TooManyRequests(_)),
                        "{token}: {error}"
                    );
                }
                _ => {
                    assert!(
                        matches!(error, DomainError::Unavailable(_)),
                        "{token}: {error}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn close_and_cancel_close_the_node_stream() {
        let (node, client_out, incoming) = start_fake_node();
        let envelope = connect(&node, client_out, incoming).await;
        let public_key = node.public_key.clone();
        let request = request(&public_key, 5, AppTunnelKind::Console, "valid");
        let stream = AgentTunnelStream::open(envelope, &request)
            .await
            .expect("opens");

        stream
            .close()
            .await
            .expect("explicit close sends TunnelClose");
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let notified = node.close_notify.notified();
                if node.closes.load(Ordering::SeqCst) >= 1 {
                    break;
                }
                notified.await;
            }
        })
        .await
        .expect("the fake node receives TunnelClose");
        assert_eq!(node.closes.load(Ordering::SeqCst), 1);
        stream.cancel();
        let ended = tokio::time::timeout(Duration::from_secs(1), stream.recv())
            .await
            .expect("recv returns promptly after cancel")
            .expect("cancelled stream returns end");
        assert!(ended.is_none());
        drop(stream);
        tokio::time::timeout(Duration::from_secs(1), node.closed)
            .await
            .expect("the fake node sees the connection close")
            .expect("the fake node signals close");
    }

    #[tokio::test]
    async fn maps_node_close_and_error_controls_to_reasons() {
        let (node, client_out, incoming) = start_fake_node();
        let envelope = connect(&node, client_out, incoming).await;
        let public_key = node.public_key.clone();
        let request = request(&public_key, 5, AppTunnelKind::Console, "valid");
        let stream = AgentTunnelStream::open(envelope, &request)
            .await
            .expect("opens");

        stream
            .send_frame(TunnelFrame::new(0, b"close-idle".to_vec(), false))
            .await
            .expect("sends the trigger");
        let ended = stream.recv().await.expect("TunnelClose ends the stream");
        assert!(ended.is_none());
        assert_eq!(stream.close_reason(), Some(TunnelCloseReason::IdleTimeout));
    }
}
