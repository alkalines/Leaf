//! Panel updater: version ordering, archive validation, and recorded update
//! status.
//!
//! The panel never rewrites its own running binary. It records every step and
//! hands replacement to the host's external updater process.

use std::cmp::Ordering;
use std::path::{Component, Path};

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The minimum free disk space, in gigabytes, an update requires.
pub const MINIMUM_UPDATE_FREE_DISK_GB: u64 = 1;

/// One step of the panel update flow, in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStep {
    /// Fetch the release archive.
    Download,
    /// Install the release's dependencies.
    InstallDependencies,
    /// Put the panel into maintenance mode.
    Maintenance,
    /// Back up the panel database.
    Backup,
    /// Hand replacement to the external updater process.
    Replace,
    /// Run the panel database migrations.
    Migrate,
}

impl UpdateStep {
    /// Every step in execution order.
    pub const ALL: [Self; 6] = [
        Self::Download,
        Self::InstallDependencies,
        Self::Maintenance,
        Self::Backup,
        Self::Replace,
        Self::Migrate,
    ];

    /// The wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::InstallDependencies => "install_dependencies",
            Self::Maintenance => "maintenance",
            Self::Backup => "backup",
            Self::Replace => "replace",
            Self::Migrate => "migrate",
        }
    }
}

/// Where one update step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    /// Not started.
    Pending,
    /// In progress.
    Running,
    /// Finished successfully.
    Succeeded,
    /// Deliberately not run.
    Skipped,
    /// Failed with a reason.
    Failed,
}

impl StepState {
    /// The wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

/// One recorded update step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStepStatus {
    /// The step.
    pub step: UpdateStep,
    /// Where it stands.
    pub state: StepState,
    /// Why it was skipped or failed.
    pub reason: Option<String>,
}

/// The overall outcome of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    /// In progress.
    Running,
    /// Finished successfully.
    Succeeded,
    /// Failed and rolled back (or rolled back where possible).
    Failed,
    /// Failed and the previous version could not be restored.
    RollbackFailed,
}

impl UpdateState {
    /// The wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::RollbackFailed => "rollback_failed",
        }
    }
}

/// The recorded state and steps of the running or last update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    current_version: String,
    target_version: String,
    state: UpdateState,
    steps: Vec<UpdateStepStatus>,
    failed_step: Option<UpdateStep>,
    reason: Option<String>,
    started_at: jiff::Timestamp,
    finished_at: Option<jiff::Timestamp>,
}

impl UpdateStatus {
    /// Start a running update record with every step pending.
    #[must_use]
    pub fn running(current_version: String, target_version: String, now: jiff::Timestamp) -> Self {
        Self {
            current_version,
            target_version,
            state: UpdateState::Running,
            steps: UpdateStep::ALL
                .into_iter()
                .map(|step| UpdateStepStatus {
                    step,
                    state: StepState::Pending,
                    reason: None,
                })
                .collect(),
            failed_step: None,
            reason: None,
            started_at: now,
            finished_at: None,
        }
    }

    /// The version the update started from.
    #[must_use]
    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    /// The version the update targets.
    #[must_use]
    pub fn target_version(&self) -> &str {
        &self.target_version
    }

    /// The overall state.
    #[must_use]
    pub fn state(&self) -> UpdateState {
        self.state
    }

    /// Every step in order.
    #[must_use]
    pub fn steps(&self) -> &[UpdateStepStatus] {
        &self.steps
    }

    /// The step that failed, when one did.
    #[must_use]
    pub fn failed_step(&self) -> Option<UpdateStep> {
        self.failed_step
    }

    /// The failure reason, when the update failed.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// When the update started.
    #[must_use]
    pub fn started_at(&self) -> jiff::Timestamp {
        self.started_at
    }

    /// When the update finished, if it has.
    #[must_use]
    pub fn finished_at(&self) -> Option<jiff::Timestamp> {
        self.finished_at
    }

    /// Mark one step as running.
    pub fn start_step(&mut self, step: UpdateStep) {
        self.set_step(step, StepState::Running, None);
    }

    /// Mark one step as succeeded.
    pub fn succeed_step(&mut self, step: UpdateStep) {
        self.set_step(step, StepState::Succeeded, None);
    }

    /// Mark one step as deliberately skipped.
    pub fn skip_step(&mut self, step: UpdateStep, reason: Option<String>) {
        self.set_step(step, StepState::Skipped, reason);
    }

    /// Mark one step as failed and the update as failed.
    pub fn fail_step(&mut self, step: UpdateStep, reason: String, now: jiff::Timestamp) {
        self.set_step(step, StepState::Failed, Some(reason.clone()));
        self.state = UpdateState::Failed;
        self.failed_step = Some(step);
        self.reason = Some(reason);
        self.finished_at = Some(now);
    }

    /// Mark the update as finished successfully.
    pub fn succeed(&mut self, now: jiff::Timestamp) {
        self.state = UpdateState::Succeeded;
        self.finished_at = Some(now);
    }

    /// Mark the update as failed with an unrecoverable rollback.
    pub fn rollback_failed(&mut self, now: jiff::Timestamp) {
        self.state = UpdateState::RollbackFailed;
        self.finished_at = Some(now);
    }

    fn set_step(&mut self, step: UpdateStep, state: StepState, reason: Option<String>) {
        if let Some(record) = self.steps.iter_mut().find(|record| record.step == step) {
            record.state = state;
            record.reason = reason;
        }
    }
}

/// A request to start a panel update.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateRequest {
    /// The target version the caller asked for, when it named one.
    pub target_version: Option<String>,
    /// Proceed even when an enabled extension is incompatible.
    pub force: bool,
    /// Acknowledge that the update proceeds without a database backup when no
    /// backup tool is available.
    pub confirm_backup: bool,
    /// Skip the database backup entirely.
    pub skip_backup: bool,
}

/// Compare two dotted panel versions.
///
/// Returns `None` when either side is not a dotted numeric version. A release
/// is newer than a prerelease of the same core version.
#[must_use]
pub fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let (left_core, left_pre) = parse_version(left)?;
    let (right_core, right_pre) = parse_version(right)?;

    let length = left_core.len().max(right_core.len());
    for index in 0..length {
        let left_part = left_core.get(index).copied().unwrap_or(0);
        let right_part = right_core.get(index).copied().unwrap_or(0);
        match left_part.cmp(&right_part) {
            Ordering::Equal => {}
            other => return Some(other),
        }
    }

    match (left_pre, right_pre) {
        (None, None) => Some(Ordering::Equal),
        (None, Some(_)) => Some(Ordering::Greater),
        (Some(_), None) => Some(Ordering::Less),
        (Some(left_pre), Some(right_pre)) => Some(compare_prerelease(left_pre, right_pre)),
    }
}

/// Whether `candidate` is strictly newer than `current`.
#[must_use]
pub fn is_newer(candidate: &str, current: &str) -> bool {
    compare_versions(candidate, current) == Some(Ordering::Greater)
}

fn parse_version(version: &str) -> Option<(Vec<u64>, Option<&str>)> {
    let trimmed = version.trim();
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.splitn(2, '-');
    let core = parts.next()?;
    if core.is_empty() {
        return None;
    }
    let numbers = core
        .split('.')
        .map(|part| {
            if part.is_empty() || !part.chars().all(|character| character.is_ascii_digit()) {
                None
            } else {
                part.parse::<u64>().ok()
            }
        })
        .collect::<Option<Vec<_>>>()?;
    Some((numbers, parts.next()))
}

fn compare_prerelease(left: &str, right: &str) -> Ordering {
    let mut left_parts = left.split('.');
    let mut right_parts = right.split('.');
    loop {
        match (left_parts.next(), right_parts.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left_part), Some(right_part)) => {
                let left_number = left_part.parse::<u64>();
                let right_number = right_part.parse::<u64>();
                let ordering = match (left_number, right_number) {
                    (Ok(left_number), Ok(right_number)) => left_number.cmp(&right_number),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => left_part.cmp(right_part),
                };
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

/// The lowercase hex SHA-256 digest of `bytes`.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};

    hex::encode(Sha256::digest(bytes))
}

/// Validate that a release archive is a readable gzip tar whose entries stay
/// inside the installation directory.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the archive is malformed, empty, or
/// contains an entry whose path or link target escapes the installation
/// directory.
pub fn validate_update_archive(payload: &[u8]) -> Result<(), DomainError> {
    let decoder = flate2::read::GzDecoder::new(payload);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive.entries().map_err(|error| {
        DomainError::validation(
            "archive",
            format!("the update archive is unreadable: {error}"),
        )
    })?;
    let mut saw_entry = false;
    for entry in entries {
        let entry = entry.map_err(|error| {
            DomainError::validation(
                "archive",
                format!("the update archive is unreadable: {error}"),
            )
        })?;
        saw_entry = true;
        let path = entry.path().map_err(|error| {
            DomainError::validation(
                "archive",
                format!("the update archive has an invalid path: {error}"),
            )
        })?;
        if escapes_install_directory(&path) {
            return Err(DomainError::validation(
                "archive",
                format!(
                    "the update archive contains a path that escapes the install directory: {}",
                    path.display()
                ),
            ));
        }
        let entry_type = entry.header().entry_type();
        if (entry_type.is_symlink() || entry_type.is_hard_link())
            && let Some(target) = entry.link_name().map_err(|error| {
                DomainError::validation(
                    "archive",
                    format!("the update archive has an invalid link target: {error}"),
                )
            })?
            && escapes_install_directory(&target)
        {
            return Err(DomainError::validation(
                "archive",
                format!(
                    "the update archive contains a link that escapes the install directory: {}",
                    target.display()
                ),
            ));
        }
    }
    if !saw_entry {
        return Err(DomainError::validation(
            "archive",
            "the update archive is empty",
        ));
    }
    Ok(())
}

fn escapes_install_directory(path: &Path) -> bool {
    path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_by_numeric_core_and_prerelease() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(is_newer("1.2.10", "1.2.9"));
        assert!(is_newer("1.2.0", "1.2.0-rc.1"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("1.2.0-rc.2", "1.2.0-rc.10"));
        assert!(!is_newer("not-a-version", "0.1.0"));
        assert_eq!(compare_versions("1.2", "1.2.0"), Some(Ordering::Equal));
    }

    #[test]
    fn a_valid_archive_passes_validation() {
        let payload = archive(&[("bin/leaf-api", b"binary"), ("share/version", b"0.2.0")]);
        validate_update_archive(&payload).expect("valid archive");
    }

    #[test]
    fn a_traversal_path_is_rejected() {
        let payload = archive_with_path("../escape.txt", b"bad");
        let refused = validate_update_archive(&payload).expect_err("refused");
        assert!(refused.to_string().contains("escapes"), "{refused}");
    }

    #[test]
    fn an_absolute_path_is_rejected() {
        let payload = archive_with_path("/etc/leaf.conf", b"bad");
        let refused = validate_update_archive(&payload).expect_err("refused");
        assert!(refused.to_string().contains("escapes"), "{refused}");
    }

    #[test]
    fn a_malformed_or_empty_archive_is_rejected() {
        assert!(validate_update_archive(b"payload").is_err());
        let empty = gzip(&[]);
        assert!(validate_update_archive(&empty).is_err());
    }

    #[test]
    fn status_tracks_steps_and_failure_outcome() {
        let now: jiff::Timestamp = "2026-12-17T10:00:00Z".parse().expect("instant");
        let mut status = UpdateStatus::running("0.1.0".to_owned(), "0.2.0".to_owned(), now);
        assert_eq!(status.state(), UpdateState::Running);
        assert_eq!(status.steps().len(), UpdateStep::ALL.len());
        assert!(
            status
                .steps()
                .iter()
                .all(|step| step.state == StepState::Pending)
        );

        status.start_step(UpdateStep::Download);
        status.succeed_step(UpdateStep::Download);
        status.fail_step(UpdateStep::Replace, "replacement failed".to_owned(), now);
        assert_eq!(status.state(), UpdateState::Failed);
        assert_eq!(status.failed_step(), Some(UpdateStep::Replace));
        assert_eq!(status.reason(), Some("replacement failed"));
        assert_eq!(
            status
                .steps()
                .iter()
                .find(|step| step.step == UpdateStep::Replace)
                .expect("replace step")
                .state,
            StepState::Failed
        );

        status.rollback_failed(now);
        assert_eq!(status.state(), UpdateState::RollbackFailed);
    }

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, content) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, path, *content)
                .expect("append");
        }
        gzip(&builder.into_inner().expect("finish"))
    }

    fn archive_with_path(path: &str, content: &[u8]) -> Vec<u8> {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        let name = path.as_bytes();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_cksum();
        let mut builder = tar::Builder::new(Vec::new());
        builder.append(&header, content).expect("append");
        gzip(&builder.into_inner().expect("finish"))
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        use std::io::Write as _;

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(bytes).expect("gzip");
        encoder.finish().expect("finish")
    }
}
