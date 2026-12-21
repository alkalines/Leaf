//! Shim reports delivered over the authenticated node channel.
//!
//! The Wings shim reports activity, install, container status, backup, and
//! transfer outcomes. Those reports leave the node as `Event` control messages
//! carrying a unique event id so the panel can acknowledge and deduplicate
//! them. The sink is a port: the composition root wires the durable
//! [`crate::NodeEventHub`] outbox here.

use std::fmt;
use std::path::PathBuf;

use async_trait::async_trait;
use node_protocol::{ControlKind, ControlMessage, ProtocolError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

pub use node_protocol::event::{
    ActivityEventPayload as ActivityReport, ArchiveCallbackEventPayload,
    ContainerStatusEventPayload, InstallLogEventPayload, ResetEventPayload,
    TransferStatusEventPayload,
};

/// A unique id the panel acknowledges and deduplicates event delivery by.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EventId(String);

impl EventId {
    /// Validate an event id from the wire.
    ///
    /// # Errors
    ///
    /// Returns [`ShimEventError::InvalidEventId`] when the id is empty, too
    /// long, or contains whitespace or control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, ShimEventError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > 128
            || value
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(ShimEventError::InvalidEventId);
        }
        Ok(Self(value))
    }

    /// Mint a fresh event id from operating system randomness.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::new_v4().to_string())
    }

    /// The id as it travels on the wire.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for EventId {
    type Error = ShimEventError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<EventId> for String {
    fn from(value: EventId) -> Self {
        value.0
    }
}

/// What kind of report a shim event carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShimEventKind {
    /// One daemon activity record.
    Activity,
    /// An install outcome or install log line.
    InstallLog,
    /// A container state change reported by Wings.
    ContainerStatus,
    /// An archive callback.
    ArchiveCallback,
    /// A transfer callback.
    TransferCallback,
    /// A backup completion callback.
    BackupCallback,
    /// A restore completion callback.
    RestoreCallback,
    /// The node reset its daemon state after a restart.
    Reset,
}

/// One report the shim delivers over the node channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShimEvent {
    event_id: EventId,
    kind: ShimEventKind,
    payload: Value,
}

impl ShimEvent {
    /// Build an event with a fresh unique id.
    #[must_use]
    pub fn new(kind: ShimEventKind, payload: Value) -> Self {
        Self {
            event_id: EventId::generate(),
            kind,
            payload,
        }
    }

    /// Rebuild an event with a known id, as after reading the outbox.
    #[must_use]
    pub fn with_event_id(event_id: EventId, kind: ShimEventKind, payload: Value) -> Self {
        Self {
            event_id,
            kind,
            payload,
        }
    }

    /// The id the panel acknowledges and deduplicates by.
    #[must_use]
    pub fn event_id(&self) -> &EventId {
        &self.event_id
    }

    /// The report kind.
    #[must_use]
    pub fn kind(&self) -> ShimEventKind {
        self.kind
    }

    /// The report payload.
    #[must_use]
    pub fn payload(&self) -> &Value {
        &self.payload
    }

    /// Encode this report as the `Event` control message the node channel sends.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError`] when the serialized event is not a JSON object.
    pub fn to_control_message(&self) -> Result<ControlMessage, ProtocolError> {
        ControlMessage::from_payload(ControlKind::Event, self)
    }
}

/// Why a shim event could not be delivered or persisted.
#[derive(Debug, Error)]
pub enum ShimEventError {
    /// The event id is not a valid non-empty identifier.
    #[error("the event id is invalid")]
    InvalidEventId,
    /// The node channel sink is unavailable.
    #[error("the node channel event sink is unavailable: {0}")]
    Unavailable(String),
    /// The outbox is full and refuses new events until the panel acknowledges
    /// older ones.
    #[error("the node event outbox is full ({capacity} events)")]
    OutboxFull {
        /// The configured maximum number of pending events.
        capacity: usize,
    },
    /// The durable outbox failed.
    #[error("the shim event outbox at {path}: {source}")]
    Io {
        /// The outbox path.
        path: PathBuf,
        /// The operating system error.
        source: std::io::Error,
    },
    /// The durable outbox held an unreadable event.
    #[error("the shim event outbox at {path} is corrupt: {detail}")]
    Corrupt {
        /// The outbox path.
        path: PathBuf,
        /// What could not be decoded.
        detail: String,
    },
}

/// The port the Wings shim reports through.
#[async_trait]
pub trait ShimEventSink: Send + Sync {
    /// Deliver one event to the node channel outbox.
    ///
    /// The event id is the acknowledgement and deduplication key: a retry of
    /// the same event must reuse it, and the panel acknowledges that id once
    /// the event is applied.
    ///
    /// # Errors
    ///
    /// Returns [`ShimEventError`] when the event cannot be persisted or sent.
    async fn publish(&self, event: ShimEvent) -> Result<(), ShimEventError>;
}
