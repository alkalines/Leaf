//! Node-originated `Event` envelopes and the panel's `EventAck` payload.
//!
//! A node reports activity, callbacks, and progress as `Event` control
//! messages carrying a unique event id. The panel applies each event once,
//! acknowledges the id, and refuses to apply a replayed id again.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ProtocolError;

/// The longest event identifier the channel accepts.
const MAX_EVENT_ID_BYTES: usize = 128;

/// One event a node delivers over the authenticated node channel.
///
/// The shape matches the node-side event outbox (`event_id`, `kind`,
/// `payload`) so the panel can decode any node report uniformly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeEventEnvelope {
    event_id: String,
    kind: String,
    payload: Value,
}

impl NodeEventEnvelope {
    /// Build an event envelope, refusing a blank or oversized event id or a
    /// blank kind.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the id or kind is blank, the
    /// id exceeds its bound, or the payload is not a JSON object.
    pub fn new(
        event_id: impl Into<String>,
        kind: impl Into<String>,
        payload: Value,
    ) -> Result<Self, ProtocolError> {
        let event_id = event_id.into();
        let kind = kind.into();
        validate_event_id(&event_id)?;
        if kind.trim().is_empty() {
            return Err(ProtocolError::Malformed("event kind is blank".to_owned()));
        }
        if !payload.is_object() {
            return Err(ProtocolError::Malformed(
                "an event payload must be a JSON object".to_owned(),
            ));
        }
        Ok(Self {
            event_id,
            kind,
            payload,
        })
    }

    /// The unique id the panel acknowledges and deduplicates by.
    #[must_use]
    pub fn event_id(&self) -> &str {
        &self.event_id
    }

    /// The report kind, such as `transfer_callback`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The report payload.
    #[must_use]
    pub fn payload(&self) -> &Value {
        &self.payload
    }

    /// Decode the payload as a typed report.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the payload does not match
    /// `T`.
    pub fn decode_payload<T: DeserializeOwned>(&self) -> Result<T, ProtocolError> {
        serde_json::from_value(self.payload.clone())
            .map_err(|error| ProtocolError::Malformed(error.to_string()))
    }
}

/// One daemon activity record a node reports over the channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityEventPayload {
    event: String,
    server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    actor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default)]
    properties: Value,
}

impl ActivityEventPayload {
    /// Build an activity report for `event` on `server`.
    #[must_use]
    pub fn new(event: impl Into<String>, server: impl Into<String>, properties: Value) -> Self {
        Self {
            event: event.into(),
            server: server.into(),
            timestamp: None,
            actor_id: None,
            ip: None,
            description: None,
            properties,
        }
    }

    /// Attach the reported timestamp.
    #[must_use]
    pub fn with_timestamp(mut self, timestamp: Option<String>) -> Self {
        self.timestamp = timestamp;
        self
    }

    /// Attach the acting user id.
    #[must_use]
    pub fn with_actor_id(mut self, actor_id: Option<String>) -> Self {
        self.actor_id = actor_id;
        self
    }

    /// Attach the client address.
    #[must_use]
    pub fn with_ip(mut self, ip: Option<String>) -> Self {
        self.ip = ip;
        self
    }

    /// Attach the optional description.
    #[must_use]
    pub fn with_description(mut self, description: Option<String>) -> Self {
        self.description = description;
        self
    }

    /// The event name, such as `server:file.write`.
    #[must_use]
    pub fn event(&self) -> &str {
        &self.event
    }

    /// The server the event concerns.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The reported timestamp, when known.
    #[must_use]
    pub fn timestamp(&self) -> Option<&str> {
        self.timestamp.as_deref()
    }

    /// The account that performed the action, when known.
    #[must_use]
    pub fn actor_id(&self) -> Option<&str> {
        self.actor_id.as_deref()
    }

    /// The client address, when known.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.ip.as_deref()
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Event-specific properties.
    #[must_use]
    pub fn properties(&self) -> &Value {
        &self.properties
    }
}

/// One install outcome report a node's Wings shim sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallLogEventPayload {
    server: String,
    successful: bool,
    reinstall: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    outcome: Option<String>,
}

impl InstallLogEventPayload {
    /// Build an install outcome report for `server`.
    #[must_use]
    pub fn new(
        server: impl Into<String>,
        successful: bool,
        reinstall: bool,
        outcome: Option<String>,
    ) -> Self {
        Self {
            server: server.into(),
            successful,
            reinstall,
            outcome,
        }
    }

    /// The server the install concerns.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// Whether the install succeeded.
    #[must_use]
    pub fn successful(&self) -> bool {
        self.successful
    }

    /// Whether the install was a reinstall.
    #[must_use]
    pub fn reinstall(&self) -> bool {
        self.reinstall
    }

    /// The shim's outcome label, when known.
    #[must_use]
    pub fn outcome(&self) -> Option<&str> {
        self.outcome.as_deref()
    }
}

/// One container status report a node's Wings shim sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerStatusEventPayload {
    server: String,
    #[serde(default)]
    previous_state: String,
    #[serde(default)]
    new_state: String,
    state: String,
}

impl ContainerStatusEventPayload {
    /// Build a container status report for `server`.
    #[must_use]
    pub fn new(
        server: impl Into<String>,
        previous_state: impl Into<String>,
        new_state: impl Into<String>,
        state: impl Into<String>,
    ) -> Self {
        Self {
            server: server.into(),
            previous_state: previous_state.into(),
            new_state: new_state.into(),
            state: state.into(),
        }
    }

    /// The server the status concerns.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The Wings state before the change.
    #[must_use]
    pub fn previous_state(&self) -> &str {
        &self.previous_state
    }

    /// The Wings state after the change.
    #[must_use]
    pub fn new_state(&self) -> &str {
        &self.new_state
    }

    /// The shim's normalized server state.
    #[must_use]
    pub fn state(&self) -> &str {
        &self.state
    }
}

/// One archive outcome report a node's Wings shim sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveCallbackEventPayload {
    server: String,
    successful: bool,
}

impl ArchiveCallbackEventPayload {
    /// Build an archive outcome report for `server`.
    #[must_use]
    pub fn new(server: impl Into<String>, successful: bool) -> Self {
        Self {
            server: server.into(),
            successful,
        }
    }

    /// The server the archive concerns.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// Whether the archive run succeeded.
    #[must_use]
    pub fn successful(&self) -> bool {
        self.successful
    }
}

/// One Wings transfer status report a node's shim sends.
///
/// This is the shim's own server-level transfer outcome, distinct from the
/// [`crate::transfer::TransferCallbackPayload`] a transfer tunnel emits with a
/// transfer id and instance binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferStatusEventPayload {
    server: String,
    state: String,
    successful: bool,
    #[serde(default)]
    source_node: String,
    #[serde(default)]
    target_node: String,
}

impl TransferStatusEventPayload {
    /// Build a transfer status report for `server`.
    #[must_use]
    pub fn new(
        server: impl Into<String>,
        state: impl Into<String>,
        successful: bool,
        source_node: impl Into<String>,
        target_node: impl Into<String>,
    ) -> Self {
        Self {
            server: server.into(),
            state: state.into(),
            successful,
            source_node: source_node.into(),
            target_node: target_node.into(),
        }
    }

    /// The server being moved.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The reported transfer state, such as `success` or `failure`.
    #[must_use]
    pub fn state(&self) -> &str {
        &self.state
    }

    /// Whether the transfer succeeded.
    #[must_use]
    pub fn successful(&self) -> bool {
        self.successful
    }

    /// The source node the shim recorded.
    #[must_use]
    pub fn source_node(&self) -> &str {
        &self.source_node
    }

    /// The target node the shim recorded.
    #[must_use]
    pub fn target_node(&self) -> &str {
        &self.target_node
    }
}

/// A node reset report sent after the node's shim restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetEventPayload {
    node: String,
}

impl ResetEventPayload {
    /// Build a reset report for `node`.
    #[must_use]
    pub fn new(node: impl Into<String>) -> Self {
        Self { node: node.into() }
    }

    /// The node that reset.
    #[must_use]
    pub fn node(&self) -> &str {
        &self.node
    }
}

/// The panel's acknowledgement of one event id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventAckPayload {
    event_id: String,
}

impl EventAckPayload {
    /// Build an acknowledgement for one event id.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the id is blank or oversized.
    pub fn new(event_id: impl Into<String>) -> Result<Self, ProtocolError> {
        let event_id = event_id.into();
        validate_event_id(&event_id)?;
        Ok(Self { event_id })
    }

    /// The acknowledged event id.
    #[must_use]
    pub fn event_id(&self) -> &str {
        &self.event_id
    }
}

fn validate_event_id(event_id: &str) -> Result<(), ProtocolError> {
    if event_id.trim().is_empty() {
        return Err(ProtocolError::Malformed("event id is blank".to_owned()));
    }
    if event_id.len() > MAX_EVENT_ID_BYTES {
        return Err(ProtocolError::Malformed("event id is too long".to_owned()));
    }
    if event_id
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(ProtocolError::Malformed(
            "event id contains whitespace or control characters".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Deserialize)]
    struct Payload {
        transfer_id: String,
        phase: String,
    }

    #[test]
    fn envelope_round_trips_and_decodes_a_typed_payload() {
        let envelope = NodeEventEnvelope::new(
            "event-1",
            "transfer_callback",
            json!({ "transfer_id": "t1", "phase": "completed" }),
        )
        .expect("valid envelope");
        let encoded = serde_json::to_value(&envelope).expect("serializes");
        assert_eq!(encoded["event_id"], "event-1");
        assert_eq!(encoded["kind"], "transfer_callback");
        let decoded: NodeEventEnvelope = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, envelope);

        let payload: Payload = decoded.decode_payload().expect("typed payload");
        assert_eq!(payload.transfer_id, "t1");
        assert_eq!(payload.phase, "completed");
    }

    #[test]
    fn blank_or_oversized_event_ids_and_acknowledgements_are_refused() {
        assert!(NodeEventEnvelope::new(" ", "kind", json!({})).is_err());
        assert!(NodeEventEnvelope::new("e", " ", json!({})).is_err());
        assert!(NodeEventEnvelope::new("e", "kind", json!([])).is_err());
        assert!(EventAckPayload::new("").is_err());
        assert!(EventAckPayload::new("x".repeat(MAX_EVENT_ID_BYTES + 1)).is_err());
        let ack = EventAckPayload::new("event-1").expect("valid ack");
        assert_eq!(ack.event_id(), "event-1");
    }

    #[test]
    fn shim_report_payloads_round_trip() {
        let activity =
            ActivityEventPayload::new("server:file.write", "srv-1", json!({ "path": "/a" }))
                .with_actor_id(Some("user-1".to_owned()))
                .with_ip(Some("203.0.113.7".to_owned()))
                .with_timestamp(Some("2026-12-15T10:00:00Z".to_owned()))
                .with_description(Some("wrote a file".to_owned()));
        let encoded = serde_json::to_value(&activity).expect("serializes");
        let decoded: ActivityEventPayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, activity);
        assert_eq!(decoded.event(), "server:file.write");
        assert_eq!(decoded.server(), "srv-1");
        assert_eq!(decoded.actor_id(), Some("user-1"));
        assert_eq!(decoded.properties()["path"], "/a");

        let install =
            InstallLogEventPayload::new("srv-1", true, false, Some("installed".to_owned()));
        let encoded = serde_json::to_value(&install).expect("serializes");
        let decoded: InstallLogEventPayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, install);
        assert!(decoded.successful());
        assert!(!decoded.reinstall());

        let status = ContainerStatusEventPayload::new("srv-1", "starting", "running", "running");
        let encoded = serde_json::to_value(&status).expect("serializes");
        let decoded: ContainerStatusEventPayload =
            serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, status);
        assert_eq!(decoded.state(), "running");

        let archive = ArchiveCallbackEventPayload::new("srv-1", false);
        let encoded = serde_json::to_value(&archive).expect("serializes");
        let decoded: ArchiveCallbackEventPayload =
            serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, archive);
        assert!(!decoded.successful());

        let transfer =
            TransferStatusEventPayload::new("srv-1", "success", true, "node-1", "node-2");
        let encoded = serde_json::to_value(&transfer).expect("serializes");
        let decoded: TransferStatusEventPayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, transfer);
        assert!(decoded.successful());

        let reset = ResetEventPayload::new("node-1");
        let encoded = serde_json::to_value(&reset).expect("serializes");
        let decoded: ResetEventPayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, reset);
        assert_eq!(decoded.node(), "node-1");
    }
}
