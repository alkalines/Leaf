//! Panel-side node event channel over the authenticated envelope.
//!
//! The panel subscribes an envelope to node-originated events with
//! `EventSubscribe`, hands every `Event` to a handler, and acknowledges the
//! event id only after the handler applied it. A handler that refuses an event
//! (for example, a success report from the wrong node) leaves it
//! unacknowledged, so the node may retry; a duplicate event id the handler
//! already applied is acknowledged again without being re-applied.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use node_protocol::event::{EventAckPayload, NodeEventEnvelope};
use node_protocol::{ControlKind, ControlMessage, ProtocolMessage};
use pq_envelope::NodePublicKey;
use tokio::sync::Mutex;

use crate::AgentPool;
use crate::envelope::{EnvelopeClient, EnvelopeSender};

/// Applies one node-originated event delivered over the authenticated channel.
#[async_trait]
pub trait NodeEventHandler: Send + Sync {
    /// Apply `event` reported by `node`.
    ///
    /// # Errors
    ///
    /// Returns the handler's refusal; the panel does not acknowledge a refused
    /// event.
    async fn handle_event(&self, node: NodeId, event: NodeEventEnvelope)
    -> Result<(), DomainError>;
}

/// Opens the envelope an event channel subscribes on.
#[async_trait]
trait EnvelopeSource: Send + Sync {
    async fn open(
        &self,
        node: NodeId,
        public_key: &NodePublicKey,
    ) -> Result<EnvelopeClient, DomainError>;
}

#[async_trait]
impl EnvelopeSource for AgentPool {
    async fn open(
        &self,
        node: NodeId,
        public_key: &NodePublicKey,
    ) -> Result<EnvelopeClient, DomainError> {
        self.envelope(node, public_key).await
    }
}

/// Maintains one event channel per node and acknowledges applied events.
pub struct AgentEventChannel {
    source: Arc<dyn EnvelopeSource>,
    handler: Arc<dyn NodeEventHandler>,
    channels: Arc<Mutex<HashMap<NodeId, Arc<EnvelopeSender>>>>,
}

impl AgentEventChannel {
    /// Build the event channel over the node pool and event handler.
    #[must_use]
    pub fn new(pool: Arc<AgentPool>, handler: Arc<dyn NodeEventHandler>) -> Self {
        let source: Arc<dyn EnvelopeSource> = pool;
        Self::with_source(source, handler)
    }

    fn with_source(source: Arc<dyn EnvelopeSource>, handler: Arc<dyn NodeEventHandler>) -> Self {
        Self {
            source,
            handler,
            channels: Arc::new(Mutex::new(HashMap::new())),
        }
    }
    /// Ensure an event channel is open to `node`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node cannot be reached or
    /// the event subscription cannot be sent.
    pub async fn ensure(
        &self,
        node: NodeId,
        public_key: &NodePublicKey,
    ) -> Result<(), DomainError> {
        if self.channels.lock().await.contains_key(&node) {
            return Ok(());
        }
        let envelope = self.source.open(node, public_key).await?;
        let (sender, mut receiver) = envelope.split();
        let subscribe = ControlMessage::new(ControlKind::EventSubscribe, serde_json::json!({}))
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        sender.send_control(&subscribe).await?;
        let sender = Arc::new(sender);
        self.channels.lock().await.insert(node, Arc::clone(&sender));
        let handler = Arc::clone(&self.handler);
        let channels = Arc::clone(&self.channels);
        let task_sender = Arc::clone(&sender);
        tokio::spawn(async move {
            loop {
                let Ok(Some(message)) = receiver.recv().await else {
                    break;
                };
                let ProtocolMessage::Control(control) = message else {
                    continue;
                };
                if control.kind() != ControlKind::Event {
                    continue;
                }
                let Ok(event) = control.payload_as::<NodeEventEnvelope>() else {
                    continue;
                };
                let event_id = event.event_id().to_owned();
                if handler.handle_event(node, event).await.is_err() {
                    continue;
                }
                let ack = EventAckPayload::new(event_id).ok().and_then(|payload| {
                    ControlMessage::from_payload(ControlKind::EventAck, &payload).ok()
                });
                let Some(ack) = ack else {
                    continue;
                };
                if task_sender.send_control(&ack).await.is_err() {
                    break;
                }
            }
            let mut map = channels.lock().await;
            if map
                .get(&node)
                .is_some_and(|current| Arc::ptr_eq(current, &sender))
            {
                map.remove(&node);
            }
        });
        Ok(())
    }

    /// Whether an event channel is currently open for `node`.
    pub async fn is_connected(&self, node: NodeId) -> bool {
        self.channels.lock().await.contains_key(&node)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use async_trait::async_trait;
    use leaf_kernel::error::DomainError;
    use leaf_kernel::id::NodeId;
    use leaf_proto::agent::v1;
    use node_protocol::event::{EventAckPayload, NodeEventEnvelope};
    use node_protocol::{ControlKind, ControlMessage, ProtocolMessage, ProtocolSession};
    use node_transport::{ExporterBinding, PeerIdentity};
    use pq_envelope::{HandshakeInit, NodePublicKey, NodeStaticKey, accept_handshake};
    use serde_json::json;
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;
    use crate::envelope::EnvelopeClient;

    fn exporter() -> ExporterBinding {
        ExporterBinding {
            bytes: [9u8; 32],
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

    struct FakeSource {
        key: Arc<NodeStaticKey>,
        exporter: ExporterBinding,
        script: Vec<NodeEventEnvelope>,
        acks: mpsc::UnboundedSender<String>,
    }

    #[async_trait]
    impl EnvelopeSource for FakeSource {
        async fn open(
            &self,
            _node: NodeId,
            _public_key: &NodePublicKey,
        ) -> Result<EnvelopeClient, DomainError> {
            let (to_node_tx, mut to_node_rx) = mpsc::channel::<v1::EnvelopeFrame>(16);
            let (to_panel_tx, to_panel_rx) =
                mpsc::channel::<Result<v1::EnvelopeFrame, tonic::Status>>(16);
            let key = Arc::clone(&self.key);
            let exporter_bytes = self.exporter.bytes;
            let script = self.script.clone();
            let acks = self.acks.clone();
            tokio::spawn(async move {
                let Some(first) = to_node_rx.recv().await else {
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
                if to_panel_tx.send(Ok(reply)).await.is_err() {
                    return;
                }
                while let Some(next) = to_node_rx.recv().await {
                    let Some(v1::envelope_frame::Payload::Record(record)) = next.payload else {
                        return;
                    };
                    let Ok(message) = session.open(&record) else {
                        return;
                    };
                    let ProtocolMessage::Control(control) = message else {
                        continue;
                    };
                    match control.kind() {
                        ControlKind::EventSubscribe => {
                            for event in &script {
                                let message =
                                    ControlMessage::from_payload(ControlKind::Event, event)
                                        .expect("valid event");
                                let Ok(record) = session.seal_control(&message, None) else {
                                    return;
                                };
                                let frame = frame(v1::envelope_frame::Payload::Record(record));
                                if to_panel_tx.send(Ok(frame)).await.is_err() {
                                    return;
                                }
                            }
                        }
                        ControlKind::EventAck => {
                            let Ok(ack) = control.payload_as::<EventAckPayload>() else {
                                return;
                            };
                            let _ = acks.send(ack.event_id().to_owned());
                        }
                        _ => {}
                    }
                }
            });
            EnvelopeClient::open_over_stream(
                to_node_tx,
                ReceiverStream::new(to_panel_rx),
                &self.exporter,
                &self.key.public_key(),
            )
            .await
        }
    }

    #[derive(Default)]
    struct CountingHandler {
        applied: AtomicUsize,
        refused: bool,
    }

    #[async_trait]
    impl NodeEventHandler for CountingHandler {
        async fn handle_event(
            &self,
            _node: NodeId,
            event: NodeEventEnvelope,
        ) -> Result<(), DomainError> {
            if self.refused && event.event_id() == "event-refused" {
                return Err(DomainError::Forbidden);
            }
            self.applied.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn activity(event_id: &str) -> NodeEventEnvelope {
        NodeEventEnvelope::new(
            event_id,
            "activity",
            json!({ "event": "server:file.write", "server": "srv-1" }),
        )
        .expect("valid event")
    }

    async fn recv_ack(receiver: &mut mpsc::UnboundedReceiver<String>) -> String {
        tokio::time::timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("an ack arrives")
            .expect("the ack channel stays open")
    }

    #[tokio::test]
    async fn a_duplicate_event_id_is_acknowledged_twice() {
        let key = Arc::new(NodeStaticKey::generate());
        let (ack_tx, mut ack_rx) = mpsc::unbounded_channel();
        let source = Arc::new(FakeSource {
            key: Arc::clone(&key),
            exporter: exporter(),
            script: vec![activity("event-dup"), activity("event-dup")],
            acks: ack_tx,
        });
        let handler = Arc::new(CountingHandler::default());
        let channel = AgentEventChannel::with_source(source, handler.clone());
        let node = NodeId::new();
        channel
            .ensure(node, &key.public_key())
            .await
            .expect("connects");

        assert_eq!(recv_ack(&mut ack_rx).await, "event-dup");
        assert_eq!(recv_ack(&mut ack_rx).await, "event-dup");
        assert_eq!(handler.applied.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_refused_event_is_not_acknowledged() {
        let key = Arc::new(NodeStaticKey::generate());
        let (ack_tx, mut ack_rx) = mpsc::unbounded_channel();
        let source = Arc::new(FakeSource {
            key: Arc::clone(&key),
            exporter: exporter(),
            script: vec![activity("event-refused"), activity("event-ok")],
            acks: ack_tx,
        });
        let handler = Arc::new(CountingHandler {
            refused: true,
            ..CountingHandler::default()
        });
        let channel = AgentEventChannel::with_source(source, handler.clone());
        let node = NodeId::new();
        channel
            .ensure(node, &key.public_key())
            .await
            .expect("connects");

        assert_eq!(recv_ack(&mut ack_rx).await, "event-ok");
        assert!(
            ack_rx.try_recv().is_err(),
            "the refused event is never acknowledged"
        );
    }
}
