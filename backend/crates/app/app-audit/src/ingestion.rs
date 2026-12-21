//! Daemon activity ingestion: filter, resolve, and record operational events.

use std::sync::Arc;

use domain_audit::{
    ActivityDraft, ActivityEntry, Actor, AuditEvent, AuditSink, AuditSource, AuditSubject,
    AuthMethod, DaemonActivityRecord,
};
use domain_servers::{ServerOwner, ServerRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AuditEventId, NodeId, ServerId, UserId};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Turns node activity events into operational activity and audit records
/// through the shared sink.
pub struct ActivityIngestionService {
    sink: Arc<dyn AuditSink>,
    servers: Arc<dyn ServerRepository>,
    clock: Arc<dyn Clock>,
}

impl ActivityIngestionService {
    /// Build the ingestion service over its ports.
    #[must_use]
    pub fn new(
        sink: Arc<dyn AuditSink>,
        servers: Arc<dyn ServerRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            sink,
            servers,
            clock,
        }
    }

    /// Ingest one activity event reported by `node_id` under `event_id`,
    /// returning the stored activity record when the event applies.
    ///
    /// Only `server:` events for servers owned by the reporting node are
    /// stored; every other event returns `Ok(None)` so the caller can
    /// acknowledge it without applying anything. A missing address defaults to
    /// loopback, and an unparseable timestamp falls back to the clock while
    /// preserving the reported value in properties.
    ///
    /// Delivery is deduplicated by `(node_id, event_id)`: the derived audit
    /// event id makes a retried delivery return the existing entry instead of
    /// appending a second one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid event id and
    /// propagates storage failures.
    pub async fn ingest_event(
        &self,
        node_id: NodeId,
        event_id: &str,
        record: &DaemonActivityRecord,
    ) -> Result<Option<ActivityEntry>, DomainError> {
        let audit_event_id = node_event_id(node_id, event_id)?;
        self.ingest_one(node_id, audit_event_id, record).await
    }

    async fn ingest_one(
        &self,
        node_id: NodeId,
        audit_event_id: AuditEventId,
        record: &DaemonActivityRecord,
    ) -> Result<Option<ActivityEntry>, DomainError> {
        if !record.event.starts_with("server:") {
            return Ok(None);
        }
        let Ok(event) = record.event.parse::<AuditEvent>() else {
            return Ok(None);
        };
        let Some(server_text) = record.server.as_deref() else {
            return Ok(None);
        };
        let Ok(server_id) = server_text.parse::<ServerId>() else {
            return Ok(None);
        };
        let Some(server) = self.servers.find_by_id(server_id).await? else {
            return Ok(None);
        };
        if server.node_id() != node_id {
            return Ok(None);
        }

        let actor = record
            .user
            .as_deref()
            .and_then(|text| text.parse::<UserId>().ok())
            .map(|user_id| Actor::user(user_id, user_id.to_string(), None, AuthMethod::Session));

        let mut properties = match &record.metadata {
            Value::Object(_) => record.metadata.clone(),
            Value::Null => json!({}),
            other => json!({ "metadata": other }),
        };

        let occurred_at = if let Some(text) = record.timestamp.as_deref() {
            if let Ok(timestamp) = text.parse::<jiff::Timestamp>() {
                timestamp
            } else {
                if let Value::Object(map) = &mut properties {
                    map.insert(
                        "reported_timestamp".to_owned(),
                        Value::String(text.to_owned()),
                    );
                }
                self.clock.now()
            }
        } else {
            self.clock.now()
        };

        let ip = record
            .ip
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("127.0.0.1")
            .to_owned();

        let mut draft = ActivityDraft::new(event, actor, occurred_at)
            .with_ip(Some(ip))
            .with_server(server_id)
            .with_node(node_id)
            .with_subject(AuditSubject::server(
                server_id,
                Some(server.name().to_owned()),
            ))
            .with_source(AuditSource::Agent)
            .with_properties(properties);
        if let ServerOwner::Organization(organization_id) = server.owner() {
            draft = draft.with_organization(organization_id);
        }

        let audit = draft.to_audit_draft().with_event_id(audit_event_id);
        let stored = self.sink.append(&audit).await?;
        Ok(Some(ActivityEntry::from(&stored)))
    }
}

/// Derive the audit idempotency key for one node event.
///
/// The node scopes its event ids to itself; hashing the node id with the event
/// id keeps two nodes that happen to reuse an id from suppressing each other's
/// activity while remaining deterministic across retries and restarts.
fn node_event_id(node_id: NodeId, event_id: &str) -> Result<AuditEventId, DomainError> {
    if event_id.is_empty()
        || event_id.len() > 128
        || event_id
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(DomainError::validation("event_id", "invalid event id"));
    }
    let mut input = Vec::with_capacity(16 + 1 + event_id.len());
    input.extend_from_slice(b"leaf.node-event\0");
    input.extend_from_slice(node_id.as_uuid().as_bytes());
    input.push(0);
    input.extend_from_slice(event_id.as_bytes());
    let digest = Sha256::digest(&input);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(AuditEventId::from_uuid(Uuid::from_bytes(bytes)))
}
