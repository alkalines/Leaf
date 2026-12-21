//! Versioned typed JSON control messages.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ProtocolError;

/// The protocol version every control message carries.
pub const PROTOCOL_VERSION: u16 = 1;

/// The largest encoded control message, in bytes.
pub const MAX_CONTROL_BYTES: usize = 64 * 1024;

/// The typed kind of a control message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    /// Ask a node for its capability snapshot.
    GetCapabilities,
    /// A node's capability snapshot.
    Capabilities,
    /// Push a desired configuration revision to a node.
    ApplyConfig,
    /// The node's structured configuration apply result.
    ApplyConfigResult,
    /// A full observed-state snapshot from a node.
    StateSnapshot,
    /// An ordered observed-state delta from a node.
    StateDelta,
    /// The panel's acknowledgement of an observed-state revision.
    StateAck,
    /// Ask a node for a pull observed-state snapshot.
    PullStateSnapshot,
    /// Ask a node to start or replace the observed-state stream.
    SubscribeObservedState,
    /// Open a scoped tunnel stream.
    TunnelOpen,
    /// The node accepted a tunnel stream.
    TunnelOpened,
    /// The node refused a tunnel stream.
    TunnelRejected,
    /// Close a tunnel stream.
    TunnelClose,
    /// The panel revoked a tunnel capability.
    TunnelRevoked,
    /// A node asks the panel to validate a direct VNC or SFTP session.
    SessionValidate,
    /// The panel marks an envelope as its direct-session control channel.
    SessionSubscribe,
    /// The panel's answer to a direct-session validation request.
    SessionValidateResult,
    /// The panel revoked a direct VNC or SFTP session.
    SessionRevoked,
    /// The panel subscribes this envelope to node-originated events.
    EventSubscribe,
    /// An activity or callback event from a node.
    Event,
    /// The panel's acknowledgement of an event id.
    EventAck,
    /// A typed refusal for a control message or binary frame the node cannot
    /// handle yet.
    Error,
}

impl ControlKind {
    /// The stable `snake_case` name the wire and error messages use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GetCapabilities => "get_capabilities",
            Self::Capabilities => "capabilities",
            Self::ApplyConfig => "apply_config",
            Self::ApplyConfigResult => "apply_config_result",
            Self::StateSnapshot => "state_snapshot",
            Self::StateDelta => "state_delta",
            Self::StateAck => "state_ack",
            Self::PullStateSnapshot => "pull_state_snapshot",
            Self::SubscribeObservedState => "subscribe_observed_state",
            Self::TunnelOpen => "tunnel_open",
            Self::TunnelOpened => "tunnel_opened",
            Self::TunnelRejected => "tunnel_rejected",
            Self::TunnelClose => "tunnel_close",
            Self::TunnelRevoked => "tunnel_revoked",
            Self::SessionValidate => "session_validate",
            Self::SessionSubscribe => "session_subscribe",
            Self::SessionValidateResult => "session_validate_result",
            Self::SessionRevoked => "session_revoked",
            Self::EventSubscribe => "event_subscribe",
            Self::Event => "event",
            Self::EventAck => "event_ack",
            Self::Error => "error",
        }
    }
}
/// A versioned typed JSON control message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlMessage {
    version: u16,
    kind: ControlKind,
    payload: Value,
}

impl ControlMessage {
    /// Build a control message of `kind` carrying a JSON object payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the payload is not a JSON
    /// object.
    pub fn new(kind: ControlKind, payload: Value) -> Result<Self, ProtocolError> {
        if !payload.is_object() {
            return Err(ProtocolError::Malformed(
                "a control payload must be a JSON object".to_owned(),
            ));
        }
        Ok(Self {
            version: PROTOCOL_VERSION,
            kind,
            payload,
        })
    }

    /// The protocol version the message carries.
    #[must_use]
    pub fn version(&self) -> u16 {
        self.version
    }

    /// The typed kind.
    #[must_use]
    pub fn kind(&self) -> ControlKind {
        self.kind
    }

    /// The JSON payload.
    #[must_use]
    pub fn payload(&self) -> &Value {
        &self.payload
    }

    /// Build a control message whose payload is the serialized typed value.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the value does not serialize
    /// to a JSON object.
    pub fn from_payload<T: Serialize>(
        kind: ControlKind,
        payload: &T,
    ) -> Result<Self, ProtocolError> {
        let value = serde_json::to_value(payload)
            .map_err(|error| ProtocolError::Malformed(error.to_string()))?;
        Self::new(kind, value)
    }

    /// Decode the payload as a typed value.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the payload does not match the
    /// typed shape.
    pub fn payload_as<T: DeserializeOwned>(&self) -> Result<T, ProtocolError> {
        serde_json::from_value(self.payload.clone())
            .map_err(|error| ProtocolError::Malformed(error.to_string()))
    }

    /// Encode the message as versioned JSON bytes.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Oversized`] when the encoded message exceeds
    /// [`MAX_CONTROL_BYTES`] and [`ProtocolError::Malformed`] when it cannot be
    /// serialized.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let bytes = serde_json::to_vec(self)
            .map_err(|error| ProtocolError::Malformed(error.to_string()))?;
        if bytes.len() > MAX_CONTROL_BYTES {
            return Err(ProtocolError::Oversized {
                len: bytes.len(),
                max: MAX_CONTROL_BYTES,
            });
        }
        Ok(bytes)
    }

    /// Decode a versioned JSON control message.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Oversized`] for a message above the bound,
    /// [`ProtocolError::UnsupportedVersion`] for another protocol version, and
    /// [`ProtocolError::Malformed`] for anything else that does not decode.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_CONTROL_BYTES {
            return Err(ProtocolError::Oversized {
                len: bytes.len(),
                max: MAX_CONTROL_BYTES,
            });
        }
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| ProtocolError::Malformed(error.to_string()))?;
        let version = value
            .get("version")
            .and_then(Value::as_u64)
            .ok_or_else(|| ProtocolError::Malformed("missing protocol version".to_owned()))?;
        let version = u16::try_from(version)
            .map_err(|_| ProtocolError::Malformed("protocol version out of range".to_owned()))?;
        if version != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion {
                found: version,
                supported: PROTOCOL_VERSION,
            });
        }
        let message: Self = serde_json::from_value(value)
            .map_err(|error| ProtocolError::Malformed(error.to_string()))?;
        if !message.payload.is_object() {
            return Err(ProtocolError::Malformed(
                "a control payload must be a JSON object".to_owned(),
            ));
        }
        Ok(message)
    }
}
