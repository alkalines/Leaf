//! Backup records, rotation, and history.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::destination::{BackupId, BackupPlanId, BackupServerId, BackupType};

/// Where a backup stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum BackupStatus {
    /// Queued or running.
    Pending,
    /// Stored successfully.
    Successful,
    /// Failed with a reason.
    Failed(String),
    /// Skipped because the server was suspended.
    Skipped(String),
    /// Restored successfully.
    Restored,
}

/// A recorded backup of a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    id: BackupId,
    server_id: ServerId,
    plan_id: Option<BackupPlanId>,
    destination_id: BackupServerId,
    kind: BackupType,
    status: BackupStatus,
    archive_path: Option<String>,
    size_bytes: u64,
    locked: bool,
    created_by: Option<UserId>,
    created_at: jiff::Timestamp,
    parent: Option<BackupId>,
}

impl Backup {
    /// Record a new pending backup.
    #[must_use]
    pub fn new(
        id: BackupId,
        server_id: ServerId,
        plan_id: Option<BackupPlanId>,
        destination_id: BackupServerId,
        backup_type: BackupType,
        created_by: Option<UserId>,
        created_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            server_id,
            plan_id,
            destination_id,
            kind: backup_type,
            status: BackupStatus::Pending,
            archive_path: None,
            size_bytes: 0,
            locked: false,
            created_by,
            created_at,
            parent: None,
        }
    }

    /// The backup identifier.
    #[must_use]
    pub fn id(&self) -> BackupId {
        self.id
    }

    /// The server the backup belongs to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The plan that produced the backup, when scheduled.
    #[must_use]
    pub fn plan_id(&self) -> Option<BackupPlanId> {
        self.plan_id
    }

    /// The destination the archive lives on.
    #[must_use]
    pub fn destination_id(&self) -> BackupServerId {
        self.destination_id
    }

    /// The backup type.
    #[must_use]
    pub fn backup_type(&self) -> BackupType {
        self.kind
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> &BackupStatus {
        &self.status
    }

    /// The archive location on the destination, once stored.
    #[must_use]
    pub fn archive_path(&self) -> Option<&str> {
        self.archive_path.as_deref()
    }

    /// The archive size in bytes.
    #[must_use]
    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    /// Whether rotation must leave the backup alone.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// The user who requested the backup, or `None` for a scheduled run.
    #[must_use]
    pub fn created_by(&self) -> Option<UserId> {
        self.created_by
    }

    /// When the backup was created.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }

    /// The parent backup in an incremental chain, when any.
    #[must_use]
    pub fn parent(&self) -> Option<BackupId> {
        self.parent
    }

    /// Link the backup to its parent in an incremental chain.
    pub fn set_parent(&mut self, parent: Option<BackupId>) {
        self.parent = parent;
    }

    /// Lock or unlock the backup against rotation.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Record a successful backup.
    pub fn mark_successful(&mut self, archive_path: String, size_bytes: u64) {
        self.archive_path = Some(archive_path);
        self.size_bytes = size_bytes;
        self.status = BackupStatus::Successful;
    }

    /// Record a failed backup with the reason.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.status = BackupStatus::Failed(reason.into());
    }

    /// Record a restore of this backup.
    pub fn mark_restored(&mut self) {
        self.status = BackupStatus::Restored;
    }

    /// Record that a scheduled backup skipped this server because it was
    /// suspended.
    pub fn mark_skipped(&mut self, reason: impl Into<String>) {
        self.status = BackupStatus::Skipped(reason.into());
    }
}

/// One member of an incremental chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainMember {
    /// The backup.
    pub backup_id: BackupId,
    /// Its role in the chain.
    pub backup_type: BackupType,
    /// The parent it builds on, when any.
    pub parent: Option<BackupId>,
}

/// The rotation plan for one server's backups: which ids to delete.
///
/// The oldest backups are deleted first; locked backups are skipped and the
/// next oldest take their place.
#[must_use]
pub fn plan_rotation(backups: &[Backup], rotation: u32) -> Vec<BackupId> {
    let keep = rotation as usize;
    if backups.len() <= keep {
        return Vec::new();
    }

    let mut ordered: Vec<&Backup> = backups.iter().collect();
    ordered.sort_by_key(|backup| backup.created_at());

    let mut excess = ordered.len() - keep;
    let mut to_delete = Vec::new();
    for backup in ordered {
        if excess == 0 {
            break;
        }
        if backup.is_locked() {
            continue;
        }
        to_delete.push(backup.id());
        excess -= 1;
    }

    to_delete
}

/// A row in the master backup history across servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupHistoryEntry {
    /// The backup.
    pub backup: Backup,
    /// The server name, for the master view.
    pub server_name: String,
}

/// A panel database backup record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelDatabaseBackup {
    /// The archive location.
    pub location: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// When it was taken.
    pub created_at: jiff::Timestamp,
}

impl PanelDatabaseBackup {
    /// Build a record of a panel database backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the location is blank.
    pub fn new(
        location: String,
        size_bytes: u64,
        created_at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if location.trim().is_empty() {
            return Err(DomainError::validation("location", "blank"));
        }

        Ok(Self {
            location,
            size_bytes,
            created_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(at_second: i64, locked: bool) -> Backup {
        let at = jiff::Timestamp::from_second(at_second).expect("valid instant");
        let mut backup = Backup::new(
            BackupId::new(),
            ServerId::new(),
            None,
            BackupServerId::new(),
            BackupType::Full,
            None,
            at,
        );
        backup.set_locked(locked);
        backup
    }

    #[test]
    fn successful_backup_records_path_and_size() {
        let mut backup = backup(1, false);
        assert_eq!(backup.status(), &BackupStatus::Pending);

        backup.mark_successful("/backups/s1.tar.zst".to_owned(), 2048);

        assert_eq!(backup.status(), &BackupStatus::Successful);
        assert_eq!(backup.archive_path(), Some("/backups/s1.tar.zst"));
        assert_eq!(backup.size_bytes(), 2048);
    }

    #[test]
    fn failure_and_skip_carry_reasons() {
        let mut failed = backup(1, false);
        failed.mark_failed("disk full");
        assert_eq!(
            failed.status(),
            &BackupStatus::Failed("disk full".to_owned())
        );

        let mut skipped = backup(2, false);
        skipped.mark_skipped("server suspended");
        assert_eq!(
            skipped.status(),
            &BackupStatus::Skipped("server suspended".to_owned())
        );
    }

    #[test]
    fn rotation_deletes_the_oldest_beyond_the_count() {
        let first = backup(1, false);
        let second = backup(2, false);
        let third = backup(3, false);
        let all = vec![first.clone(), second.clone(), third.clone()];

        let to_delete = plan_rotation(&all, 2);

        assert_eq!(to_delete, vec![first.id()]);
    }

    #[test]
    fn rotation_skips_locked_backups() {
        let locked = backup(1, true);
        let second = backup(2, false);
        let third = backup(3, false);
        let all = vec![locked.clone(), second.clone(), third.clone()];

        let to_delete = plan_rotation(&all, 2);

        assert_eq!(to_delete, vec![second.id()]);
        assert!(!to_delete.contains(&locked.id()));
    }

    #[test]
    fn rotation_keeps_everything_within_the_count() {
        let all = vec![backup(1, false), backup(2, false)];
        assert_eq!(plan_rotation(&all, 2), Vec::new());
    }

    #[test]
    fn panel_backup_requires_a_location() {
        let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
        assert!(PanelDatabaseBackup::new(" ".to_owned(), 1, at).is_err());
        PanelDatabaseBackup::new("/var/backups/panel.sql.gz".to_owned(), 100, at).expect("valid");
    }
}
