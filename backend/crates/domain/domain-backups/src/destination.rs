//! Backup destinations and backup plans.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cron::CronExpression;

macro_rules! identifier {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(Uuid);

            impl $name {
                /// Generate a fresh identifier.
                #[must_use]
                pub fn new() -> Self {
                    Self(Uuid::now_v7())
                }

                /// Wrap an existing UUID.
                #[must_use]
                pub fn from_uuid(value: Uuid) -> Self {
                    Self(value)
                }

                /// The underlying UUID.
                #[must_use]
                pub fn as_uuid(&self) -> Uuid {
                    self.0
                }
            }

            impl Default for $name {
                fn default() -> Self {
                    Self::new()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(formatter, "{}", self.0)
                }
            }

            impl FromStr for $name {
                type Err = DomainError;

                fn from_str(text: &str) -> Result<Self, Self::Err> {
                    Uuid::parse_str(text).map(Self).map_err(|_| {
                        DomainError::validation(stringify!($name), "not a uuid")
                    })
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.0.serialize(serializer)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    Uuid::deserialize(deserializer).map(Self)
                }
            }
        )*
    };
}

identifier! {
    /// Identifier of a backup destination.
    BackupServerId,
    /// Identifier of a backup plan.
    BackupPlanId,
    /// Identifier of a backup record.
    BackupId,
    /// Identifier of a restore attempt.
    RestoreId,
    /// Identifier of a backup host.
    BackupHostId,
}

/// The storage kind a backup destination uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupServerKind {
    /// The panel host's filesystem.
    Local,
    /// A remote host over SSH.
    Ssh,
    /// An FTP server.
    Ftp,
    /// An S3-compatible bucket.
    S3,
    /// Dropbox.
    Dropbox,
    /// Google Drive.
    GoogleDrive,
    /// `OneDrive`.
    OneDrive,
    /// A `Backuply` chain destination.
    Backuply,
}

impl BackupServerKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 8] {
        [
            Self::Local,
            Self::Ssh,
            Self::Ftp,
            Self::S3,
            Self::Dropbox,
            Self::GoogleDrive,
            Self::OneDrive,
            Self::Backuply,
        ]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Ssh => "ssh",
            Self::Ftp => "ftp",
            Self::S3 => "s3",
            Self::Dropbox => "dropbox",
            Self::GoogleDrive => "google_drive",
            Self::OneDrive => "onedrive",
            Self::Backuply => "backuply",
        }
    }
}

impl fmt::Display for BackupServerKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BackupServerKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "local" => Ok(Self::Local),
            "ssh" => Ok(Self::Ssh),
            "ftp" => Ok(Self::Ftp),
            "s3" => Ok(Self::S3),
            "dropbox" => Ok(Self::Dropbox),
            "google_drive" => Ok(Self::GoogleDrive),
            "onedrive" => Ok(Self::OneDrive),
            "backuply" => Ok(Self::Backuply),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown backup server kind `{other}`"),
            )),
        }
    }
}

/// Encrypted destination credentials.
///
/// The ciphertext is never exposed in read models; the adapter decrypts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCredentials {
    ciphertext: String,
}

impl BackupCredentials {
    /// Build credentials from a non-empty ciphertext.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn new(ciphertext: String) -> Result<Self, DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("credentials", "blank"));
        }

        Ok(Self { ciphertext })
    }

    /// The ciphertext, for the adapter that decrypts it.
    #[must_use]
    pub fn ciphertext(&self) -> &str {
        &self.ciphertext
    }
}

/// The result of testing a destination's connectivity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectivityResult {
    /// The destination answered.
    Reachable,
    /// The destination refused or was unreachable.
    Failed(String),
}

/// A registered backup destination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupServer {
    id: BackupServerId,
    name: String,
    kind: BackupServerKind,
    bucket: String,
    directory: String,
    /// The remote host (with optional port) the destination answers on.
    #[serde(default)]
    endpoint: Option<String>,
    credentials: Option<BackupCredentials>,
    nodes: BTreeSet<NodeId>,
}

impl BackupServer {
    /// Register a destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, or when an
    /// S3 destination has no bucket.
    pub fn new(
        id: BackupServerId,
        name: String,
        kind: BackupServerKind,
        bucket: String,
        directory: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if kind == BackupServerKind::S3 && bucket.trim().is_empty() {
            return Err(DomainError::validation("bucket", "blank"));
        }

        Ok(Self {
            id,
            name,
            kind,
            bucket,
            directory,
            endpoint: None,
            credentials: None,
            nodes: BTreeSet::new(),
        })
    }

    /// The remote host the destination answers on.
    #[must_use]
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    /// Set the remote host the destination answers on.
    pub fn set_endpoint(&mut self, endpoint: Option<String>) {
        self.endpoint = endpoint.filter(|value| !value.trim().is_empty());
    }

    /// The destination identifier.
    #[must_use]
    pub fn id(&self) -> BackupServerId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The storage kind.
    #[must_use]
    pub fn kind(&self) -> BackupServerKind {
        self.kind
    }

    /// The bucket name, for object storage.
    #[must_use]
    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// The directory or prefix inside the bucket.
    #[must_use]
    pub fn directory(&self) -> &str {
        &self.directory
    }

    /// Whether credentials are stored, without exposing them.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        self.credentials.is_some()
    }

    /// The ciphertext, for an adapter that decrypts it.
    #[must_use]
    pub fn credentials_ciphertext(&self) -> Option<&str> {
        self.credentials.as_ref().map(BackupCredentials::ciphertext)
    }

    /// The nodes allowed to use the destination.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// Store encrypted credentials.
    pub fn set_credentials(&mut self, credentials: Option<BackupCredentials>) {
        self.credentials = credentials;
    }

    /// Allow a node to use the destination.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Whether a node may use the destination.
    #[must_use]
    pub fn is_allowed_for(&self, node: NodeId) -> bool {
        self.nodes.is_empty() || self.nodes.contains(&node)
    }

    /// The node backup store schema that reaches this destination.
    #[must_use]
    pub fn store_schema(&self) -> &'static str {
        match self.kind {
            BackupServerKind::Local => "node_local",
            BackupServerKind::S3 => "s3",
            other => other.as_str(),
        }
    }

    /// The node backup store configuration that reaches this destination.
    ///
    /// The decrypted credentials may be a JSON object of store settings, such
    /// as `{"access_key":"...","secret_key":"..."}`; any other text is kept as
    /// the store's secret for object storage or as the destination credentials.
    #[must_use]
    pub fn store_configuration(&self, credentials: Option<&str>) -> BTreeMap<String, String> {
        let mut configuration = BTreeMap::new();
        let bucket = self.bucket.trim();
        if !bucket.is_empty() {
            configuration.insert("bucket".to_owned(), bucket.to_owned());
        }
        let directory = self.directory.trim();
        if !directory.is_empty() {
            configuration.insert("directory".to_owned(), directory.to_owned());
        }
        if let Some(endpoint) = self.endpoint.as_deref().map(str::trim)
            && !endpoint.is_empty()
        {
            configuration.insert("endpoint".to_owned(), endpoint.to_owned());
        }
        if let Some(credentials) = credentials.map(str::trim).filter(|value| !value.is_empty()) {
            if let Ok(entries) = serde_json::from_str::<BTreeMap<String, String>>(credentials) {
                configuration.extend(entries);
            } else if self.kind == BackupServerKind::S3 {
                configuration.insert("secret_key".to_owned(), credentials.to_owned());
            } else {
                configuration.insert("credentials".to_owned(), credentials.to_owned());
            }
        }
        configuration
    }

    /// The archive location this destination stores for a server's backup.
    #[must_use]
    pub fn archive_location(&self, server_id: ServerId, backup_id: BackupId) -> String {
        let archive = format!("{server_id}/{backup_id}.tar.gz");
        let directory = self.directory.trim().trim_matches('/');
        if self.kind == BackupServerKind::Local || directory.is_empty() {
            archive
        } else {
            format!("{directory}/{archive}")
        }
    }
}

/// How a backup copies data relative to earlier backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupType {
    /// A complete copy.
    Full,
    /// Changes since the last full backup.
    Differential,
    /// Changes since the last backup of any type.
    Incremental,
    /// A `Backuply` chain.
    BackuplyChain,
}

impl BackupType {
    /// Every type, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [
            Self::Full,
            Self::Differential,
            Self::Incremental,
            Self::BackuplyChain,
        ]
    }

    /// The wire form of the type.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Differential => "differential",
            Self::Incremental => "incremental",
            Self::BackuplyChain => "backuply_chain",
        }
    }
}

/// How a plan chooses full, differential, and incremental backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackupScheme {
    /// Every run is a full backup.
    #[default]
    AlwaysFull,
    /// A full backup each week and incremental backups on other days.
    WeeklyFullDailyIncremental,
    /// A monthly full backup, weekly differentials, and daily incrementals.
    MonthlyFullWeeklyDifferentialDailyIncremental,
    /// The plan's own backup type follows its cron expression.
    CustomCron,
}

impl BackupScheme {
    /// Every scheme, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [
            Self::AlwaysFull,
            Self::WeeklyFullDailyIncremental,
            Self::MonthlyFullWeeklyDifferentialDailyIncremental,
            Self::CustomCron,
        ]
    }

    /// The wire form of the scheme.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AlwaysFull => "always_full",
            Self::WeeklyFullDailyIncremental => "weekly_full_daily_incremental",
            Self::MonthlyFullWeeklyDifferentialDailyIncremental => {
                "monthly_full_weekly_differential_daily_incremental"
            }
            Self::CustomCron => "custom_cron",
        }
    }
}

impl fmt::Display for BackupScheme {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BackupScheme {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::all()
            .into_iter()
            .find(|scheme| scheme.as_str() == text)
            .ok_or_else(|| {
                DomainError::validation("scheme", format!("unknown backup scheme `{text}`"))
            })
    }
}

/// The scheduling priority a backup process or its I/O runs with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackupPriority {
    /// Runs below normal priority.
    Low,
    /// Runs at the system default priority.
    #[default]
    Normal,
    /// Runs above normal priority.
    High,
}

impl BackupPriority {
    /// Every priority, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Low, Self::Normal, Self::High]
    }

    /// The wire form of the priority.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }
}

impl fmt::Display for BackupPriority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BackupPriority {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::all()
            .into_iter()
            .find(|priority| priority.as_str() == text)
            .ok_or_else(|| {
                DomainError::validation("priority", format!("unknown priority `{text}`"))
            })
    }
}

/// A reusable schedule and retention policy for backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPlan {
    id: BackupPlanId,
    name: String,
    backup_type: BackupType,
    #[serde(default)]
    scheme: BackupScheme,
    frequency_cron: String,
    run_time: String,
    rotation: u32,
    #[serde(default)]
    chain_rotation: Option<u32>,
    #[serde(default)]
    incremental_rotation: Option<u32>,
    compression: bool,
    #[serde(default)]
    process_priority: BackupPriority,
    #[serde(default)]
    io_priority: BackupPriority,
    #[serde(default)]
    io_speed_limit: u32,
    #[serde(default)]
    target: Option<BackupServerId>,
    #[serde(default)]
    host_id: Option<BackupHostId>,
    backup_limit: Option<u32>,
    restore_limit: Option<u32>,
}

impl BackupPlan {
    /// Create a plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, the cron is
    /// malformed, the rotation is zero, no destination or host is selected, or
    /// a limit is zero.
    #[expect(
        clippy::too_many_arguments,
        reason = "a plan carries its schedule and retention fields as one record"
    )]
    pub fn new(
        id: BackupPlanId,
        name: String,
        backup_type: BackupType,
        scheme: BackupScheme,
        frequency_cron: String,
        run_time: String,
        rotation: u32,
        compression: bool,
        target: Option<BackupServerId>,
        host_id: Option<BackupHostId>,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        CronExpression::parse(&frequency_cron)?;
        if rotation == 0 {
            return Err(DomainError::validation("rotation", "must be at least 1"));
        }
        if target.is_none() && host_id.is_none() {
            return Err(DomainError::validation(
                "target",
                "a backup destination or host is required",
            ));
        }

        Ok(Self {
            id,
            name,
            backup_type,
            scheme,
            frequency_cron,
            run_time,
            rotation,
            chain_rotation: None,
            incremental_rotation: None,
            compression,
            process_priority: BackupPriority::Normal,
            io_priority: BackupPriority::Normal,
            io_speed_limit: 0,
            target,
            host_id,
            backup_limit: None,
            restore_limit: None,
        })
    }

    /// The plan identifier.
    #[must_use]
    pub fn id(&self) -> BackupPlanId {
        self.id
    }

    /// The plan name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The backup type.
    #[must_use]
    pub fn backup_type(&self) -> BackupType {
        self.backup_type
    }

    /// The backup scheme.
    #[must_use]
    pub fn scheme(&self) -> BackupScheme {
        self.scheme
    }

    /// The cron expression.
    #[must_use]
    pub fn frequency_cron(&self) -> &str {
        &self.frequency_cron
    }

    /// The run time.
    #[must_use]
    pub fn run_time(&self) -> &str {
        &self.run_time
    }

    /// How many backups the rotation keeps.
    #[must_use]
    pub fn rotation(&self) -> u32 {
        self.rotation
    }

    /// How many chains the chain rotation keeps, when set.
    #[must_use]
    pub fn chain_rotation(&self) -> Option<u32> {
        self.chain_rotation
    }

    /// How many incremental members each chain keeps, when set.
    #[must_use]
    pub fn incremental_rotation(&self) -> Option<u32> {
        self.incremental_rotation
    }

    /// Whether archives are compressed.
    #[must_use]
    pub fn compression(&self) -> bool {
        self.compression
    }

    /// The process priority for backup work.
    #[must_use]
    pub fn process_priority(&self) -> BackupPriority {
        self.process_priority
    }

    /// The I/O priority for backup work.
    #[must_use]
    pub fn io_priority(&self) -> BackupPriority {
        self.io_priority
    }

    /// The I/O speed limit in KiB per second; zero is unlimited.
    #[must_use]
    pub fn io_speed_limit(&self) -> u32 {
        self.io_speed_limit
    }

    /// The destination backups go to, when set.
    #[must_use]
    pub fn target(&self) -> Option<BackupServerId> {
        self.target
    }

    /// The backup host backups go to, when set.
    #[must_use]
    pub fn host_id(&self) -> Option<BackupHostId> {
        self.host_id
    }

    /// The maximum number of backups, when limited.
    #[must_use]
    pub fn backup_limit(&self) -> Option<u32> {
        self.backup_limit
    }

    /// The maximum number of restores, when limited.
    #[must_use]
    pub fn restore_limit(&self) -> Option<u32> {
        self.restore_limit
    }

    /// Whether the plan's cron expression matches `now`.
    #[must_use]
    pub fn matches_cron(&self, now: jiff::Timestamp) -> bool {
        CronExpression::parse(&self.frequency_cron).is_ok_and(|cron| cron.matches(now))
    }

    /// The backup type a run at `now` produces under the plan's scheme.
    #[must_use]
    pub fn backup_type_at(&self, now: jiff::Timestamp) -> BackupType {
        let local = now.to_zoned_datetime(jiff::tz::TimeZone::UTC);
        let date = local.datetime().date();
        match self.scheme {
            BackupScheme::AlwaysFull => BackupType::Full,
            BackupScheme::WeeklyFullDailyIncremental => {
                if date.weekday().to_sunday_zero_offset() == 0 {
                    BackupType::Full
                } else {
                    BackupType::Incremental
                }
            }
            BackupScheme::MonthlyFullWeeklyDifferentialDailyIncremental => {
                if date.day() == 1 {
                    BackupType::Full
                } else if date.weekday().to_sunday_zero_offset() == 0 {
                    BackupType::Differential
                } else {
                    BackupType::Incremental
                }
            }
            BackupScheme::CustomCron => self.backup_type,
        }
    }

    /// Set the backup and restore limits, rejecting zero.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a limit is zero.
    pub fn set_limits(
        &mut self,
        backup_limit: Option<u32>,
        restore_limit: Option<u32>,
    ) -> Result<(), DomainError> {
        if backup_limit == Some(0) {
            return Err(DomainError::validation("backup_limit", "must be positive"));
        }
        if restore_limit == Some(0) {
            return Err(DomainError::validation("restore_limit", "must be positive"));
        }

        self.backup_limit = backup_limit;
        self.restore_limit = restore_limit;
        Ok(())
    }

    /// Replace the rotation count, rejecting zero.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the rotation is zero.
    pub fn set_rotation(&mut self, rotation: u32) -> Result<(), DomainError> {
        if rotation == 0 {
            return Err(DomainError::validation("rotation", "must be at least 1"));
        }
        self.rotation = rotation;
        Ok(())
    }

    /// Set the separate chain and incremental rotation counts, rejecting zero.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a count is zero.
    pub fn set_rotation_counts(
        &mut self,
        chain_rotation: Option<u32>,
        incremental_rotation: Option<u32>,
    ) -> Result<(), DomainError> {
        if chain_rotation == Some(0) {
            return Err(DomainError::validation(
                "chain_rotation",
                "must be at least 1",
            ));
        }
        if incremental_rotation == Some(0) {
            return Err(DomainError::validation(
                "incremental_rotation",
                "must be at least 1",
            ));
        }
        self.chain_rotation = chain_rotation;
        self.incremental_rotation = incremental_rotation;
        Ok(())
    }

    /// Set the process and I/O priorities.
    pub fn set_priorities(
        &mut self,
        process_priority: BackupPriority,
        io_priority: BackupPriority,
    ) {
        self.process_priority = process_priority;
        self.io_priority = io_priority;
    }

    /// Set the I/O speed limit in KiB per second; zero is unlimited.
    pub fn set_io_speed_limit(&mut self, limit: u32) {
        self.io_speed_limit = limit;
    }

    /// Set the backup host target.
    pub fn set_host_id(&mut self, host_id: Option<BackupHostId>) {
        self.host_id = host_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s3_destination_requires_a_bucket() {
        let error = BackupServer::new(
            BackupServerId::new(),
            "s3".to_owned(),
            BackupServerKind::S3,
            " ".to_owned(),
            "backups".to_owned(),
        )
        .expect_err("blank bucket");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "bucket"));

        let destination = BackupServer::new(
            BackupServerId::new(),
            "s3".to_owned(),
            BackupServerKind::S3,
            "leaf-backups".to_owned(),
            "prod".to_owned(),
        )
        .expect("valid s3 destination");
        assert_eq!(destination.bucket(), "leaf-backups");
    }

    #[test]
    fn destination_credentials_are_encrypted_and_never_exposed_directly() {
        let mut destination = BackupServer::new(
            BackupServerId::new(),
            "s3".to_owned(),
            BackupServerKind::S3,
            "bucket".to_owned(),
            "prefix".to_owned(),
        )
        .expect("valid");
        assert!(!destination.has_credentials());

        destination.set_credentials(Some(
            BackupCredentials::new("enc:v1:secret".to_owned()).expect("valid"),
        ));

        assert!(destination.has_credentials());
        assert_eq!(destination.credentials_ciphertext(), Some("enc:v1:secret"));
    }

    #[test]
    fn destination_allows_its_nodes_or_every_node_when_unrestricted() {
        let mut destination = BackupServer::new(
            BackupServerId::new(),
            "local".to_owned(),
            BackupServerKind::Local,
            String::new(),
            "/var/backups".to_owned(),
        )
        .expect("valid");
        let node = NodeId::new();

        assert!(destination.is_allowed_for(node));
        destination.add_node(node);
        assert!(destination.is_allowed_for(node));
        assert!(!destination.is_allowed_for(NodeId::new()));
    }

    #[test]
    fn plan_rejects_zero_rotation_and_zero_limits() {
        let error = BackupPlan::new(
            BackupPlanId::new(),
            "daily".to_owned(),
            BackupType::Full,
            BackupScheme::AlwaysFull,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            0,
            true,
            Some(BackupServerId::new()),
            None,
        )
        .expect_err("zero rotation");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "rotation"));

        let mut plan = BackupPlan::new(
            BackupPlanId::new(),
            "daily".to_owned(),
            BackupType::Full,
            BackupScheme::AlwaysFull,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            true,
            Some(BackupServerId::new()),
            None,
        )
        .expect("valid plan");
        assert_eq!(plan.rotation(), 7);
        assert!(plan.set_limits(Some(0), None).is_err());
        assert!(plan.set_limits(None, Some(0)).is_err());
        assert!(plan.set_rotation(0).is_err());
        assert!(plan.set_rotation_counts(Some(0), None).is_err());
        assert!(plan.set_rotation_counts(None, Some(0)).is_err());
        plan.set_limits(Some(5), Some(2)).expect("valid limits");
        plan.set_rotation_counts(Some(2), Some(5))
            .expect("valid rotation counts");
        assert_eq!(plan.backup_limit(), Some(5));
        assert_eq!(plan.restore_limit(), Some(2));
        assert_eq!(plan.chain_rotation(), Some(2));
        assert_eq!(plan.incremental_rotation(), Some(5));
        plan.set_priorities(BackupPriority::High, BackupPriority::Low);
        plan.set_io_speed_limit(1024);
        assert_eq!(plan.process_priority(), BackupPriority::High);
        assert_eq!(plan.io_priority(), BackupPriority::Low);
        assert_eq!(plan.io_speed_limit(), 1024);
    }

    #[test]
    fn plan_rejects_invalid_cron_and_missing_target() {
        let error = BackupPlan::new(
            BackupPlanId::new(),
            "daily".to_owned(),
            BackupType::Full,
            BackupScheme::AlwaysFull,
            "0 25 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            true,
            Some(BackupServerId::new()),
            None,
        )
        .expect_err("invalid hour");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "hour"));

        let error = BackupPlan::new(
            BackupPlanId::new(),
            "daily".to_owned(),
            BackupType::Full,
            BackupScheme::AlwaysFull,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            true,
            None,
            None,
        )
        .expect_err("missing target");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "target"));

        assert!(BackupScheme::from_str("always_full").is_ok());
        assert!(BackupScheme::from_str("custom_cron").is_ok());
        assert!(BackupScheme::from_str("never").is_err());
        assert!(BackupPriority::from_str("high").is_ok());
        assert!(BackupPriority::from_str("urgent").is_err());
    }

    #[test]
    fn scheme_picks_the_backup_type_for_the_run_day() {
        let weekly = BackupPlan::new(
            BackupPlanId::new(),
            "weekly".to_owned(),
            BackupType::Full,
            BackupScheme::WeeklyFullDailyIncremental,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            false,
            Some(BackupServerId::new()),
            None,
        )
        .expect("valid plan");
        let sunday: jiff::Timestamp = "2026-12-20T02:00:00Z".parse().expect("valid");
        let monday: jiff::Timestamp = "2026-12-21T02:00:00Z".parse().expect("valid");
        assert_eq!(weekly.backup_type_at(sunday), BackupType::Full);
        assert_eq!(weekly.backup_type_at(monday), BackupType::Incremental);

        let monthly = BackupPlan::new(
            BackupPlanId::new(),
            "monthly".to_owned(),
            BackupType::Full,
            BackupScheme::MonthlyFullWeeklyDifferentialDailyIncremental,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            false,
            Some(BackupServerId::new()),
            None,
        )
        .expect("valid plan");
        let first: jiff::Timestamp = "2026-12-01T02:00:00Z".parse().expect("valid");
        assert_eq!(monthly.backup_type_at(first), BackupType::Full);
        assert_eq!(monthly.backup_type_at(sunday), BackupType::Differential);
        assert_eq!(monthly.backup_type_at(monday), BackupType::Incremental);
    }

    #[test]
    fn every_kind_round_trips() {
        for kind in BackupServerKind::all() {
            assert_eq!(
                BackupServerKind::from_str(kind.as_str()).expect("known"),
                kind
            );
        }
        assert!(BackupServerKind::from_str("ftp").is_ok());
        assert!(BackupServerKind::from_str("backuply").is_ok());
        assert!(BackupServerKind::from_str("carrier-pigeon").is_err());
    }

    #[test]
    fn destination_maps_to_a_node_backup_store() {
        let local = BackupServer::new(
            BackupServerId::new(),
            "local".to_owned(),
            BackupServerKind::Local,
            String::new(),
            "/var/backups".to_owned(),
        )
        .expect("valid");
        assert_eq!(local.store_schema(), "node_local");
        let configuration = local.store_configuration(None);
        assert_eq!(
            configuration.get("directory").map(String::as_str),
            Some("/var/backups")
        );
        assert!(!configuration.contains_key("bucket"));
        let server_id = ServerId::new();
        let backup_id = BackupId::new();
        assert_eq!(
            local.archive_location(server_id, backup_id),
            format!("{server_id}/{backup_id}.tar.gz")
        );

        let mut s3 = BackupServer::new(
            BackupServerId::new(),
            "s3".to_owned(),
            BackupServerKind::S3,
            "leaf-backups".to_owned(),
            "prod".to_owned(),
        )
        .expect("valid");
        s3.set_endpoint(Some("s3.example.com".to_owned()));
        assert_eq!(s3.store_schema(), "s3");
        let configuration =
            s3.store_configuration(Some(r#"{"access_key":"key","secret_key":"secret"}"#));
        assert_eq!(
            configuration.get("bucket").map(String::as_str),
            Some("leaf-backups")
        );
        assert_eq!(
            configuration.get("endpoint").map(String::as_str),
            Some("s3.example.com")
        );
        assert_eq!(
            configuration.get("access_key").map(String::as_str),
            Some("key")
        );
        assert_eq!(
            configuration.get("secret_key").map(String::as_str),
            Some("secret")
        );
        assert_eq!(
            s3.archive_location(server_id, backup_id),
            format!("prod/{server_id}/{backup_id}.tar.gz")
        );
        let opaque = s3.store_configuration(Some("s3-secret"));
        assert_eq!(
            opaque.get("secret_key").map(String::as_str),
            Some("s3-secret")
        );

        let ssh = BackupServer::new(
            BackupServerId::new(),
            "ssh".to_owned(),
            BackupServerKind::Ssh,
            String::new(),
            "/backups".to_owned(),
        )
        .expect("valid");
        assert_eq!(ssh.store_schema(), "ssh");
    }
}
