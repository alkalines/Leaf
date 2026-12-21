//! Panel-side control channel for direct VNC and SFTP sessions.
//!
//! The node asks the panel to validate a direct session over an authenticated
//! envelope marked with `SessionSubscribe`; the panel answers with
//! `SessionValidateResult` and pushes `SessionRevoked` when permissions or
//! credentials change.

use std::collections::HashMap;
use std::sync::Arc;

use crate::AgentPool;
use crate::envelope::EnvelopeSender;
use crate::tunnel::protocol_kind;
use app_tunnel::{SessionRevocationNotifier, TunnelKind};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::NodeId;
use node_protocol::session_auth::{
    SessionRevokedPayload, SessionValidatePayload, SessionValidateResultPayload,
};
use node_protocol::tunnel::TunnelInstanceRef;
use node_protocol::{ControlKind, ControlMessage, ProtocolMessage};
use pq_envelope::NodePublicKey;
use tokio::sync::Mutex;

/// Validates a direct session for the panel.
#[async_trait]
pub trait SessionValidateHandler: Send + Sync {
    /// Decide whether the direct session may proceed.
    ///
    /// # Errors
    ///
    /// Returns the handler's failure; the panel answers the node with a
    /// refusal carrying the error text.
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError>;
}

/// Maintains one direct-session control envelope per node and answers the
/// node's validation requests.
pub struct AgentSessionControl {
    pool: Arc<AgentPool>,
    handler: Arc<dyn SessionValidateHandler>,
    channels: Arc<Mutex<HashMap<NodeId, Arc<EnvelopeSender>>>>,
}

impl AgentSessionControl {
    /// Build the control adapter over the node pool and validation handler.
    #[must_use]
    pub fn new(pool: Arc<AgentPool>, handler: Arc<dyn SessionValidateHandler>) -> Self {
        Self {
            pool,
            handler,
            channels: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Ensure a session-control envelope is open to `node`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node cannot be reached or
    /// the control subscription cannot be sent.
    pub async fn ensure(
        &self,
        node: NodeId,
        public_key: &NodePublicKey,
    ) -> Result<(), DomainError> {
        if self.channels.lock().await.contains_key(&node) {
            return Ok(());
        }
        let envelope = self.pool.envelope(node, public_key).await?;
        let (sender, mut receiver) = envelope.split();
        let subscribe = ControlMessage::new(ControlKind::SessionSubscribe, serde_json::json!({}))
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
                if control.kind() != ControlKind::SessionValidate {
                    continue;
                }
                let Some(response) = session_validate_response(&control, handler.as_ref()).await
                else {
                    continue;
                };
                if task_sender.send_control(&response).await.is_err() {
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

    /// Whether a control envelope is currently open for `node`.
    pub async fn is_connected(&self, node: NodeId) -> bool {
        self.channels.lock().await.contains_key(&node)
    }
}

async fn session_validate_response(
    control: &ControlMessage,
    handler: &dyn SessionValidateHandler,
) -> Option<ControlMessage> {
    let request = match control.payload_as::<SessionValidatePayload>() {
        Ok(request) => request,
        Err(error) => {
            return ControlMessage::new(
                ControlKind::Error,
                serde_json::json!({ "code": "malformed", "message": error.to_string() }),
            )
            .ok();
        }
    };
    let request_id = request.request_id().to_owned();
    let result = match handler.validate(request).await {
        Ok(result) => result,
        Err(error) => {
            let reason = error.to_string();
            SessionValidateResultPayload::new(request_id, false, Some(&reason)).ok()?
        }
    };
    ControlMessage::from_payload(ControlKind::SessionValidateResult, &result).ok()
}

#[async_trait]
impl SessionRevocationNotifier for AgentSessionControl {
    async fn revoked(
        &self,
        node_id: NodeId,
        capability_id: &str,
        instance: &GrantInstance,
        kind: TunnelKind,
        reason: &str,
    ) -> Result<(), DomainError> {
        let instance = TunnelInstanceRef::new(instance.kind(), instance.id())
            .map_err(|error| DomainError::validation("instance", error.to_string()))?;
        let payload = SessionRevokedPayload::new(
            Some(capability_id),
            Some(instance),
            Some(protocol_kind(kind)),
            reason,
        )
        .map_err(|error| DomainError::validation("session", error.to_string()))?;
        let message = ControlMessage::from_payload(ControlKind::SessionRevoked, &payload)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let sender = self.channels.lock().await.get(&node_id).cloned();
        let Some(sender) = sender else {
            return Ok(());
        };
        sender.send_control(&message).await
    }
}
