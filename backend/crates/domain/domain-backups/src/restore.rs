//! Restore lifecycle records: one restore attempt into a server.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::destination::{BackupHostId, BackupId, BackupServerId, RestoreId};

/// Where a restore attempt stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreStatus {
    /// Accepted and waiting for the server to be ready.
    Pending,
    /// The node is restoring the archive.
    Running,
    /// The node finished the restore.
    Completed,
    /// The restore failed with the recorded error.
    Failed,
}

/// One restore attempt into a server.
///
/// The record is created before the node is asked to restore and moves through
/// `pending`, `running`, and one terminal state. A node or worker restart fails
/// any record still pending or running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreRecord {
    id: RestoreId,
    server_id: ServerId,
    #[serde(default)]
    backup_id: Option<BackupId>,
    #[serde(default)]
    host_id: Option<BackupHostId>,
    #[serde(default)]
    destination_id: Option<BackupServerId>,
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    truncate: bool,
    status: RestoreStatus,
    #[serde(default)]
    error: Option<String>,
    created_at: jiff::Timestamp,
    #[serde(default)]
    started_at: Option<jiff::Timestamp>,
    #[serde(default)]
    completed_at: Option<jiff::Timestamp>,
    #[serde(default)]
    dispatched_at: Option<jiff::Timestamp>,
}

impl RestoreRecord {
    /// Record a restore that was accepted but has not started on the node.
    #[must_use]
    pub fn pending(
        id: RestoreId,
        server_id: ServerId,
        backup_id: Option<BackupId>,
        host_id: Option<BackupHostId>,
        archive: Option<String>,
        truncate: bool,
        created_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            server_id,
            backup_id,
            host_id,
            destination_id: None,
            archive,
            source_url: None,
            truncate,
            status: RestoreStatus::Pending,
            error: None,
            created_at,
            started_at: None,
            completed_at: None,
            dispatched_at: None,
        }
    }

    /// Record a restore accepted from a public archive URL.
    #[must_use]
    pub fn pending_url(
        id: RestoreId,
        server_id: ServerId,
        url: String,
        truncate: bool,
        created_at: jiff::Timestamp,
    ) -> Self {
        let mut record = Self::pending(id, server_id, None, None, None, truncate, created_at);
        record.source_url = Some(url);
        record
    }

    /// The restore identifier.
    #[must_use]
    pub fn id(&self) -> RestoreId {
        self.id
    }

    /// The server being restored.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The backup being restored, when the restore names one.
    #[must_use]
    pub fn backup_id(&self) -> Option<BackupId> {
        self.backup_id
    }

    /// The backup host holding the archive, when the backup is hosted.
    #[must_use]
    pub fn host_id(&self) -> Option<BackupHostId> {
        self.host_id
    }

    /// The legacy destination holding the archive, when the backup is
    /// destination-backed.
    #[must_use]
    pub fn destination_id(&self) -> Option<BackupServerId> {
        self.destination_id
    }

    /// Record the legacy destination holding the archive.
    pub fn set_destination_id(&mut self, destination_id: Option<BackupServerId>) {
        self.destination_id = destination_id;
    }

    /// The archive location on the host or node, when known.
    #[must_use]
    pub fn archive(&self) -> Option<&str> {
        self.archive.as_deref()
    }
    /// The public archive URL, when the restore downloads from a URL.
    #[must_use]
    pub fn source_url(&self) -> Option<&str> {
        self.source_url.as_deref()
    }

    /// Whether the restore replaces existing files.
    #[must_use]
    pub fn truncate(&self) -> bool {
        self.truncate
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> RestoreStatus {
        self.status
    }

    /// The failure reason, once the restore failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// When the restore was accepted.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }

    /// When the node started restoring.
    #[must_use]
    pub fn started_at(&self) -> Option<jiff::Timestamp> {
        self.started_at
    }

    /// When the restore reached a terminal state.
    #[must_use]
    pub fn completed_at(&self) -> Option<jiff::Timestamp> {
        self.completed_at
    }

    /// Whether the restore has not reached a terminal state.
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        matches!(self.status, RestoreStatus::Pending | RestoreStatus::Running)
    }

    /// When the panel sent the restore request to the node.
    #[must_use]
    pub fn dispatched_at(&self) -> Option<jiff::Timestamp> {
        self.dispatched_at
    }

    /// Whether the panel already sent the restore request to the node.
    #[must_use]
    pub fn is_dispatched(&self) -> bool {
        self.dispatched_at.is_some()
    }

    /// Record that the panel sent the restore request to the node.
    pub fn mark_dispatched(&mut self, at: jiff::Timestamp) {
        self.dispatched_at = Some(at);
    }

    /// Mark the restore as running on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the restore is not pending.
    pub fn start(&mut self, at: jiff::Timestamp) -> Result<(), DomainError> {
        if self.status != RestoreStatus::Pending {
            return Err(DomainError::conflict("the restore is not pending"));
        }
        self.status = RestoreStatus::Running;
        self.started_at = Some(at);
        Ok(())
    }

    /// Mark the restore as completed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the restore is not running.
    pub fn complete(&mut self, at: jiff::Timestamp) -> Result<(), DomainError> {
        if self.status != RestoreStatus::Running {
            return Err(DomainError::conflict("the restore is not running"));
        }
        self.status = RestoreStatus::Completed;
        self.error = None;
        self.completed_at = Some(at);
        Ok(())
    }

    /// Record the restore failure and its reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the restore already finished.
    pub fn fail(
        &mut self,
        reason: impl Into<String>,
        at: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        if !self.is_in_progress() {
            return Err(DomainError::conflict("the restore already finished"));
        }
        self.status = RestoreStatus::Failed;
        self.error = Some(reason.into());
        self.completed_at = Some(at);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> RestoreRecord {
        RestoreRecord::pending(
            RestoreId::new(),
            ServerId::new(),
            Some(BackupId::new()),
            Some(BackupHostId::new()),
            Some("/backups/a.tar".to_owned()),
            true,
            "2026-12-17T12:00:00Z".parse().expect("valid"),
        )
    }

    #[test]
    fn pending_restore_starts_runs_and_completes() {
        let mut restore = record();
        assert_eq!(restore.status(), RestoreStatus::Pending);
        assert!(restore.is_in_progress());

        restore
            .start("2026-12-17T12:00:01Z".parse().expect("valid"))
            .expect("starts");
        assert_eq!(restore.status(), RestoreStatus::Running);
        assert!(restore.started_at().is_some());

        restore
            .complete("2026-12-17T12:00:02Z".parse().expect("valid"))
            .expect("completes");
        assert_eq!(restore.status(), RestoreStatus::Completed);
        assert!(restore.completed_at().is_some());
        assert!(restore.error().is_none());
        assert!(!restore.is_in_progress());
    }

    #[test]
    fn running_restore_failure_records_the_error() {
        let mut restore = record();
        restore
            .start("2026-12-17T12:00:01Z".parse().expect("valid"))
            .expect("starts");
        restore
            .fail(
                "archive corrupt",
                "2026-12-17T12:00:02Z".parse().expect("valid"),
            )
            .expect("fails");
        assert_eq!(restore.status(), RestoreStatus::Failed);
        assert_eq!(restore.error(), Some("archive corrupt"));
        assert!(restore.completed_at().is_some());
    }

    #[test]
    fn pending_restore_fails_on_recovery_and_finished_restore_cannot_change() {
        let mut restore = record();
        restore
            .fail(
                "the node restarted",
                "2026-12-17T12:00:02Z".parse().expect("valid"),
            )
            .expect("pending restores fail");
        assert_eq!(restore.status(), RestoreStatus::Failed);

        let at = "2026-12-17T12:00:03Z".parse().expect("valid");
        assert!(restore.start(at).is_err());
        assert!(restore.complete(at).is_err());
        assert!(restore.fail("again", at).is_err());
    }

    #[test]
    fn a_url_restore_records_its_source() {
        let record = RestoreRecord::pending_url(
            RestoreId::new(),
            ServerId::new(),
            "https://example.com/a.tar.gz".to_owned(),
            true,
            "2026-12-17T12:00:00Z".parse().expect("valid"),
        );
        assert_eq!(record.source_url(), Some("https://example.com/a.tar.gz"));
        assert!(record.backup_id().is_none());
        assert!(record.truncate());
    }

    #[test]
    fn a_destination_restore_records_its_destination() {
        let mut record = record();
        let destination = BackupServerId::new();
        record.set_destination_id(Some(destination));
        assert_eq!(record.destination_id(), Some(destination));
        let serialized = serde_json::to_string(&record).expect("serializes");
        let parsed: RestoreRecord = serde_json::from_str(&serialized).expect("deserializes");
        assert_eq!(parsed.destination_id(), Some(destination));
    }
}
