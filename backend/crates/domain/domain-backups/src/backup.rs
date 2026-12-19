//! Backup records, rotation, and history.

use std::collections::{BTreeMap, BTreeSet};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::destination::{BackupHostId, BackupId, BackupPlanId, BackupServerId, BackupType};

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
#[expect(
    clippy::struct_excessive_bools,
    reason = "a backup record carries four independent flags the API renders separately"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    id: BackupId,
    server_id: ServerId,
    plan_id: Option<BackupPlanId>,
    destination_id: Option<BackupServerId>,
    #[serde(default)]
    host_id: Option<BackupHostId>,
    #[serde(default)]
    node_id: Option<NodeId>,
    kind: BackupType,
    status: BackupStatus,
    archive_path: Option<String>,
    size_bytes: u64,
    locked: bool,
    created_by: Option<UserId>,
    created_at: jiff::Timestamp,
    parent: Option<BackupId>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    ignored_files: Vec<String>,
    #[serde(default)]
    include_configuration: bool,
    #[serde(default)]
    configuration: Option<serde_json::Value>,
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    completed_at: Option<jiff::Timestamp>,
    #[serde(default)]
    server_name: Option<String>,
    #[serde(default)]
    server_owner: Option<UserId>,
    #[serde(default)]
    orphaned: bool,
    #[serde(default)]
    scheduled: bool,
    #[serde(default)]
    dispatched_at: Option<jiff::Timestamp>,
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
            destination_id: Some(destination_id),
            host_id: None,
            node_id: None,
            kind: backup_type,
            status: BackupStatus::Pending,
            archive_path: None,
            size_bytes: 0,
            locked: false,
            created_by,
            created_at,
            parent: None,
            name: String::new(),
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: None,
            checksum: None,
            completed_at: None,
            server_name: None,
            server_owner: None,
            orphaned: false,
            scheduled: false,
            dispatched_at: None,
        }
    }

    /// Record a new pending backup on a backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new_hosted(
        id: BackupId,
        server_id: ServerId,
        host_id: BackupHostId,
        name: String,
        created_by: Option<UserId>,
        created_at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        Ok(Self {
            id,
            server_id,
            plan_id: None,
            destination_id: None,
            host_id: Some(host_id),
            node_id: None,
            kind: BackupType::Full,
            status: BackupStatus::Pending,
            archive_path: None,
            size_bytes: 0,
            locked: false,
            created_by,
            created_at,
            parent: None,
            name,
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: None,
            checksum: None,
            completed_at: None,
            server_name: None,
            server_owner: None,
            orphaned: false,
            scheduled: false,
            dispatched_at: None,
        })
    }

    /// Record a scheduled backup that was skipped before starting.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a skipped backup records its server, plan, target, name, and reason"
    )]
    pub fn skipped(
        id: BackupId,
        server_id: ServerId,
        plan_id: Option<BackupPlanId>,
        destination_id: Option<BackupServerId>,
        host_id: Option<BackupHostId>,
        name: String,
        created_at: jiff::Timestamp,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id,
            server_id,
            plan_id,
            destination_id,
            host_id,
            node_id: None,
            kind: BackupType::Full,
            status: BackupStatus::Skipped(reason.into()),
            archive_path: None,
            size_bytes: 0,
            locked: false,
            created_by: None,
            created_at,
            parent: None,
            name,
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: None,
            checksum: None,
            completed_at: None,
            server_name: None,
            server_owner: None,
            orphaned: false,
            scheduled: true,
            dispatched_at: None,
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

    /// Record the plan that produced the backup.
    pub fn set_plan_id(&mut self, plan_id: Option<BackupPlanId>) {
        self.plan_id = plan_id;
    }

    /// Set the backup type.
    pub fn set_backup_type(&mut self, backup_type: BackupType) {
        self.kind = backup_type;
    }

    /// The destination the archive lives on, for a legacy destination backup.
    #[must_use]
    pub fn destination_id(&self) -> Option<BackupServerId> {
        self.destination_id
    }

    /// The backup host the archive lives on, when the backup was hosted.
    #[must_use]
    pub fn host_id(&self) -> Option<BackupHostId> {
        self.host_id
    }
    /// The node that holds the archive, when it lives on a node.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// Record the node that holds the archive.
    pub fn set_node_id(&mut self, node: Option<NodeId>) {
        self.node_id = node;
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

    /// Whether the backup is still running.
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        matches!(self.status, BackupStatus::Pending)
    }

    /// Whether the backup finished successfully.
    #[must_use]
    pub fn is_successful(&self) -> bool {
        matches!(
            self.status,
            BackupStatus::Successful | BackupStatus::Restored
        )
    }

    /// When the panel sent the backup request to the node.
    #[must_use]
    pub fn dispatched_at(&self) -> Option<jiff::Timestamp> {
        self.dispatched_at
    }

    /// Whether the panel already sent the backup request to the node.
    #[must_use]
    pub fn is_dispatched(&self) -> bool {
        self.dispatched_at.is_some()
    }

    /// Record that the panel sent the backup request to the node.
    pub fn mark_dispatched(&mut self, at: jiff::Timestamp) {
        self.dispatched_at = Some(at);
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Rename the backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }

    /// The files and patterns the archive leaves out.
    #[must_use]
    pub fn ignored_files(&self) -> &[String] {
        &self.ignored_files
    }

    /// Replace the ignored files.
    pub fn set_ignored_files(&mut self, ignored_files: Vec<String>) {
        self.ignored_files = ignored_files;
    }

    /// Whether the archive includes the server configuration.
    #[must_use]
    pub fn include_configuration(&self) -> bool {
        self.include_configuration
    }

    /// Set whether the archive includes the server configuration.
    pub fn set_include_configuration(&mut self, include: bool) {
        self.include_configuration = include;
    }

    /// The server configuration document stored with the backup, when included.
    #[must_use]
    pub fn configuration(&self) -> Option<&serde_json::Value> {
        self.configuration.as_ref()
    }

    /// Store the server configuration document with the backup.
    pub fn set_configuration(&mut self, configuration: Option<serde_json::Value>) {
        self.configuration = configuration;
    }

    /// The archive location on the destination or host, once stored.
    #[must_use]
    pub fn archive_path(&self) -> Option<&str> {
        self.archive_path.as_deref()
    }

    /// The archive size in bytes.
    #[must_use]
    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    /// The archive checksum, once the node reports it.
    #[must_use]
    pub fn checksum(&self) -> Option<&str> {
        self.checksum.as_deref()
    }

    /// When the node reported completion.
    #[must_use]
    pub fn completed_at(&self) -> Option<jiff::Timestamp> {
        self.completed_at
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

    /// The server's name, kept after the server is deleted.
    #[must_use]
    pub fn server_name(&self) -> Option<&str> {
        self.server_name.as_deref()
    }

    /// Record the server's name for the master and orphaned views.
    pub fn set_server_name(&mut self, name: String) {
        self.server_name = Some(name);
    }

    /// The owner of the server when the backup was taken.
    #[must_use]
    pub fn server_owner(&self) -> Option<UserId> {
        self.server_owner
    }

    /// Record the owner of the server the backup belongs to.
    pub fn set_server_owner(&mut self, owner: Option<UserId>) {
        self.server_owner = owner;
    }

    /// Whether the server was deleted while the backup was kept.
    #[must_use]
    pub fn is_orphaned(&self) -> bool {
        self.orphaned
    }

    /// Keep the backup after its server is deleted.
    pub fn mark_orphaned(&mut self) {
        self.orphaned = true;
    }

    /// Whether a schedule created the backup.
    #[must_use]
    pub fn is_scheduled(&self) -> bool {
        self.scheduled
    }

    /// Mark whether a schedule created the backup.
    pub fn set_scheduled(&mut self, scheduled: bool) {
        self.scheduled = scheduled;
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

    /// Record a successful backup with the node's checksum and completion time.
    pub fn complete_success(
        &mut self,
        archive_path: String,
        size_bytes: u64,
        checksum: String,
        completed_at: jiff::Timestamp,
    ) {
        self.archive_path = Some(archive_path);
        self.size_bytes = size_bytes;
        self.checksum = Some(checksum);
        self.completed_at = Some(completed_at);
        self.status = BackupStatus::Successful;
    }

    /// Record a failed backup: unlocked and with zero bytes.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.status = BackupStatus::Failed(reason.into());
        self.size_bytes = 0;
        self.locked = false;
        self.checksum = None;
        self.completed_at = None;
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

    /// Refuse deleting a locked successful backup; a failed backup is always
    /// deletable.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the backup is locked and
    /// successful.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if self.locked && self.is_successful() {
            return Err(DomainError::conflict(
                "a locked backup cannot be deleted until it is unlocked",
            ));
        }
        Ok(())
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

/// The rotation plan for one server's backups under a plan's overall, chain,
/// and incremental counts.
///
/// Chain rotation removes the oldest complete chains first, incremental
/// rotation removes the oldest incremental leaves of each chain, and overall
/// rotation removes the oldest remaining backups. Locked backups are skipped.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "chain grouping, chain rotation, incremental trimming, and overall rotation read as one policy"
)]
pub fn plan_rotation_with_chains(
    backups: &[Backup],
    rotation: u32,
    chain_rotation: Option<u32>,
    incremental_rotation: Option<u32>,
) -> Vec<BackupId> {
    let by_id: BTreeMap<BackupId, &Backup> =
        backups.iter().map(|backup| (backup.id(), backup)).collect();
    let mut chains: BTreeMap<BackupId, Vec<&Backup>> = BTreeMap::new();
    for backup in backups {
        let root = chain_root(backup, &by_id);
        chains.entry(root).or_default().push(backup);
    }
    for members in chains.values_mut() {
        members.sort_by_key(|backup| backup.created_at());
    }
    let mut ordered_chains: Vec<(BackupId, Vec<&Backup>)> = chains.into_iter().collect();
    ordered_chains
        .sort_by_key(|(_, members)| members.iter().map(|backup| backup.created_at()).min());

    let mut deleted: Vec<BackupId> = Vec::new();
    if let Some(keep) = chain_rotation {
        let keep = usize::try_from(keep).unwrap_or(usize::MAX);
        while ordered_chains.len() > keep {
            let Some(position) = ordered_chains
                .iter()
                .position(|(_, members)| members.iter().all(|backup| !backup.is_locked()))
            else {
                break;
            };
            let (_, members) = ordered_chains.remove(position);
            for backup in members {
                if !deleted.contains(&backup.id()) {
                    deleted.push(backup.id());
                }
            }
        }
    }

    if let Some(keep) = incremental_rotation {
        let keep = usize::try_from(keep).unwrap_or(usize::MAX);
        for (_, members) in &ordered_chains {
            loop {
                let remaining: Vec<&Backup> = members
                    .iter()
                    .copied()
                    .filter(|backup| !deleted.contains(&backup.id()))
                    .collect();
                let incrementals: Vec<&Backup> = remaining
                    .iter()
                    .copied()
                    .filter(|backup| {
                        matches!(
                            backup.backup_type(),
                            BackupType::Incremental | BackupType::Differential
                        )
                    })
                    .collect();
                if incrementals.len() <= keep {
                    break;
                }
                let Some(leaf) = incrementals.iter().find(|backup| {
                    !backup.is_locked()
                        && !remaining
                            .iter()
                            .any(|child| child.parent() == Some(backup.id()))
                }) else {
                    break;
                };
                deleted.push(leaf.id());
            }
        }
    }

    if chain_rotation.is_some() {
        let keep = usize::try_from(rotation).unwrap_or(usize::MAX);
        let remaining_count = |deleted: &[BackupId]| {
            backups
                .iter()
                .filter(|backup| !deleted.contains(&backup.id()))
                .count()
        };
        let mut remaining_chains = ordered_chains;
        remaining_chains
            .retain(|(_, members)| members.iter().any(|backup| !deleted.contains(&backup.id())));
        while remaining_count(&deleted) > keep {
            let Some(position) = remaining_chains.iter().position(|(_, members)| {
                members
                    .iter()
                    .filter(|backup| !deleted.contains(&backup.id()))
                    .all(|backup| !backup.is_locked())
            }) else {
                break;
            };
            let (_, members) = remaining_chains.remove(position);
            for backup in members {
                if !deleted.contains(&backup.id()) {
                    deleted.push(backup.id());
                }
            }
        }
    } else {
        let remaining: Vec<Backup> = backups
            .iter()
            .filter(|backup| !deleted.contains(&backup.id()))
            .cloned()
            .collect();
        for id in plan_rotation(&remaining, rotation) {
            if !deleted.contains(&id) {
                deleted.push(id);
            }
        }
    }

    deleted
}

fn chain_root(backup: &Backup, by_id: &BTreeMap<BackupId, &Backup>) -> BackupId {
    let mut current = backup;
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(current.id()) {
            return current.id();
        }
        match current
            .parent()
            .and_then(|parent| by_id.get(&parent).copied())
        {
            Some(parent) if parent.id() != current.id() => current = parent,
            _ => return current.id(),
        }
    }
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
    fn chain_rotation_deletes_only_the_oldest_complete_chain() {
        let mut full_a = backup(1, false);
        full_a.set_backup_type(BackupType::Full);
        let mut incremental_a = backup(2, false);
        incremental_a.set_backup_type(BackupType::Incremental);
        incremental_a.set_parent(Some(full_a.id()));
        let mut full_b = backup(3, false);
        full_b.set_backup_type(BackupType::Full);
        let all = vec![full_a.clone(), incremental_a.clone(), full_b.clone()];

        let to_delete = plan_rotation_with_chains(&all, 10, Some(1), None);

        assert!(to_delete.contains(&full_a.id()));
        assert!(to_delete.contains(&incremental_a.id()));
        assert!(!to_delete.contains(&full_b.id()));
        assert_eq!(to_delete.len(), 2);
    }

    #[test]
    fn incremental_rotation_keeps_chain_members_linked() {
        let mut full = backup(1, false);
        full.set_backup_type(BackupType::Full);
        let mut first = backup(2, false);
        first.set_backup_type(BackupType::Incremental);
        first.set_parent(Some(full.id()));
        let mut second = backup(3, false);
        second.set_backup_type(BackupType::Incremental);
        second.set_parent(Some(first.id()));
        let mut third = backup(4, false);
        third.set_backup_type(BackupType::Incremental);
        third.set_parent(Some(second.id()));
        let all = vec![full.clone(), first.clone(), second.clone(), third.clone()];

        let to_delete = plan_rotation_with_chains(&all, 10, None, Some(2));

        assert_eq!(to_delete, vec![third.id()]);
    }

    #[test]
    fn panel_backup_requires_a_location() {
        let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
        assert!(PanelDatabaseBackup::new(" ".to_owned(), 1, at).is_err());
        PanelDatabaseBackup::new("/var/backups/panel.sql.gz".to_owned(), 100, at).expect("valid");
    }
}
