//! Daemon activity ingestion: filter, resolve, and record operational events.

use std::sync::Arc;

use domain_audit::{
    ActivityDraft, ActivityEntry, Actor, AuditDraft, AuditEvent, AuditOutcome, AuditSink,
    AuditSource, AuditSubject, AuthMethod, DaemonActivityRecord,
};
use domain_servers::{ServerOwner, ServerRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde_json::{Value, json};

/// Turns node-daemon activity batches into operational activity and audit
/// records through the shared sink.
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

    /// Ingest one batch reported by `node_id`, returning the stored activity
    /// records.
    ///
    /// Only `server:` events for servers owned by the reporting node are
    /// stored. A missing address defaults to loopback, and an unparseable
    /// timestamp falls back to the clock while preserving the reported value
    /// in properties. Security- or status-relevant events also append an
    /// audit entry in the same transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ingest_batch(
        &self,
        node_id: NodeId,
        records: &[DaemonActivityRecord],
    ) -> Result<Vec<ActivityEntry>, DomainError> {
        let mut stored = Vec::new();
        for record in records {
            if let Some(entry) = self.ingest_one(node_id, record).await? {
                stored.push(entry);
            }
        }
        Ok(stored)
    }

    async fn ingest_one(
        &self,
        node_id: NodeId,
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
            .with_subject(AuditSubject::server(
                server_id,
                Some(server.name().to_owned()),
            ))
            .with_source(AuditSource::Agent)
            .with_properties(properties.clone());
        if let ServerOwner::Organization(organization_id) = server.owner() {
            draft = draft.with_organization(organization_id);
        }

        let stored = ActivityEntry::new(draft.clone());
        if is_audit_worthy(event) {
            let mut audit = AuditDraft::new(
                event,
                Actor::agent(node_id, node_id.to_string()),
                occurred_at,
            )
            .with_outcome(AuditOutcome::Success)
            .with_server(server_id)
            .with_node(node_id)
            .with_subject(AuditSubject::server(
                server_id,
                Some(server.name().to_owned()),
            ))
            .with_source(AuditSource::Agent)
            .with_properties(properties);
            if let ServerOwner::Organization(organization_id) = server.owner() {
                audit = audit.with_organization(organization_id);
            }
            self.sink.append_with_activity(&audit, Some(&draft)).await?;
        } else {
            self.sink.append_activity(&draft).await?;
        }

        Ok(Some(stored))
    }
}

fn is_audit_worthy(event: AuditEvent) -> bool {
    matches!(
        event,
        AuditEvent::ServerCrashed
            | AuditEvent::ServerSftpDenied
            | AuditEvent::ServerPowerStart
            | AuditEvent::ServerPowerStop
            | AuditEvent::ServerPowerRestart
            | AuditEvent::ServerPowerKill
    )
}
