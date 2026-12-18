//! Backup destinations and backup plans.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

/// A reusable schedule and retention policy for backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPlan {
    id: BackupPlanId,
    name: String,
    backup_type: BackupType,
    frequency_cron: String,
    run_time: String,
    rotation: u32,
    compression: bool,
    target: BackupServerId,
    backup_limit: Option<u32>,
    restore_limit: Option<u32>,
}

impl BackupPlan {
    /// Create a plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or cron is blank, the
    /// rotation is zero, or a limit is zero.
    #[expect(
        clippy::too_many_arguments,
        reason = "a plan carries its schedule and retention fields as one record"
    )]
    pub fn new(
        id: BackupPlanId,
        name: String,
        backup_type: BackupType,
        frequency_cron: String,
        run_time: String,
        rotation: u32,
        compression: bool,
        target: BackupServerId,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if frequency_cron.trim().is_empty() {
            return Err(DomainError::validation("frequency_cron", "blank"));
        }
        if rotation == 0 {
            return Err(DomainError::validation("rotation", "must be at least 1"));
        }

        Ok(Self {
            id,
            name,
            backup_type,
            frequency_cron,
            run_time,
            rotation,
            compression,
            target,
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

    /// Whether archives are compressed.
    #[must_use]
    pub fn compression(&self) -> bool {
        self.compression
    }

    /// The destination backups go to.
    #[must_use]
    pub fn target(&self) -> BackupServerId {
        self.target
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
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            0,
            true,
            BackupServerId::new(),
        )
        .expect_err("zero rotation");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "rotation"));

        let mut plan = BackupPlan::new(
            BackupPlanId::new(),
            "daily".to_owned(),
            BackupType::Full,
            "0 2 * * *".to_owned(),
            "02:00".to_owned(),
            7,
            true,
            BackupServerId::new(),
        )
        .expect("valid plan");
        assert_eq!(plan.rotation(), 7);
        assert!(plan.set_limits(Some(0), None).is_err());
        assert!(plan.set_limits(None, Some(0)).is_err());
        assert!(plan.set_rotation(0).is_err());
        plan.set_limits(Some(5), Some(2)).expect("valid limits");
        assert_eq!(plan.backup_limit(), Some(5));
        assert_eq!(plan.restore_limit(), Some(2));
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
}
