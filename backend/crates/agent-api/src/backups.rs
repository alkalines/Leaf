//! Backup and transfer payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::bytes;

/// Where a backup stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupStatus {
    /// The backup is still running.
    InProgress,
    /// The archive was stored.
    Successful,
    /// The backup failed.
    Failed,
}

/// Where a backup archive is stored. `schema` is `node_local`, `s3`, or an
/// extension-registered adapter name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupStore {
    /// The store adapter schema.
    pub schema: String,
    /// Adapter-specific configuration.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
    /// The archive key or path inside the store.
    #[serde(default)]
    pub location: String,
}

/// Request to start a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateBackupRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The panel's backup id.
    pub backup_id: String,
    /// The display name.
    pub name: String,
    /// Files and patterns to leave out of the archive.
    #[serde(default)]
    pub ignored_files: Vec<String>,
    /// Whether the archive includes the server configuration.
    #[serde(default)]
    pub include_configuration: bool,
    /// The server configuration document, when included.
    #[serde(default, with = "bytes")]
    pub configuration: Vec<u8>,
    /// The store that receives the archive.
    pub store: BackupStore,
}

/// A finished backup as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupArchive {
    /// The panel's backup id.
    pub backup_id: String,
    /// The completion status.
    pub status: BackupStatus,
    /// Archive size in bytes.
    pub size_bytes: u64,
    /// Archive checksum, as the provider computes it.
    pub checksum: String,
    /// Where the archive lives inside the selected store.
    pub location: String,
    /// Completion time in milliseconds since the Unix epoch.
    pub completed_at_unix_ms: i64,
}

/// Request to delete a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteBackupRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The panel's backup id.
    pub backup_id: String,
    /// The store holding the archive.
    pub store: BackupStore,
}

/// Request to download a backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadBackupRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The panel's backup id.
    pub backup_id: String,
    /// The store holding the archive.
    pub store: BackupStore,
}

/// A downloaded backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadBackupResponse {
    /// The archive bytes, base64-encoded.
    #[serde(with = "bytes")]
    pub content: Vec<u8>,
}

/// Request to restore a backup into an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreBackupRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// An archive already on the node, when no store or URL is named.
    #[serde(default)]
    pub archive: String,
    /// Whether to remove existing files before extracting.
    #[serde(default)]
    pub truncate: bool,
    /// The panel's backup id, when restoring a recorded backup.
    #[serde(default)]
    pub backup_id: String,
    /// The store holding the archive, when restoring from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<BackupStore>,
    /// A public archive URL to download and restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Where an exported instance goes and the credential that authorizes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportInstanceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The node the instance leaves.
    pub source_node: String,
    /// The node the instance moves to.
    pub target_node: String,
    /// The target allocations reserved for the move.
    #[serde(default)]
    pub allocations: Vec<String>,
    /// The transfer credential.
    #[serde(default)]
    pub credential: String,
}

/// An exported archive to import and the credential that authorizes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportInstanceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The node the instance leaves.
    pub source_node: String,
    /// The node the instance moves to.
    pub target_node: String,
    /// The target allocations reserved for the move.
    #[serde(default)]
    pub allocations: Vec<String>,
    /// The transfer credential.
    #[serde(default)]
    pub credential: String,
    /// The exported archive, base64-encoded.
    #[serde(with = "bytes")]
    pub archive: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> BackupStore {
        BackupStore {
            schema: "node_local".to_owned(),
            configuration: BTreeMap::new(),
            location: "leaf-1/backup-1.tar.gz".to_owned(),
        }
    }

    #[test]
    fn a_backup_store_round_trips() {
        let encoded = serde_json::to_value(store()).expect("encoded");
        assert_eq!(encoded["schema"], "node_local");
        assert_eq!(encoded["location"], "leaf-1/backup-1.tar.gz");
        let decoded: BackupStore = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, store());
    }

    #[test]
    fn a_create_backup_request_round_trips_with_its_configuration() {
        let request = CreateBackupRequest {
            provider_id: "leaf-1".to_owned(),
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: vec!["*.log".to_owned()],
            include_configuration: true,
            configuration: b"{}".to_vec(),
            store: store(),
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded["configuration"], "e30=");
        let decoded: CreateBackupRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);
    }

    #[test]
    fn backup_status_and_archive_round_trip() {
        let archive = BackupArchive {
            backup_id: "backup-1".to_owned(),
            status: BackupStatus::Successful,
            size_bytes: 1024,
            checksum: "abc".to_owned(),
            location: "leaf-1/backup-1.tar.gz".to_owned(),
            completed_at_unix_ms: 1_700_000_000_000,
        };
        let encoded = serde_json::to_value(&archive).expect("encoded");
        assert_eq!(encoded["status"], "successful");
        let decoded: BackupArchive = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, archive);
    }

    #[test]
    fn download_backup_response_carries_base64_bytes() {
        let response = DownloadBackupResponse {
            content: b"archive".to_vec(),
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert_eq!(encoded, json!({ "content": "YXJjaGl2ZQ==" }));
        let decoded: DownloadBackupResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);
    }

    #[test]
    fn transfer_requests_round_trip_their_archive_and_allocations() {
        let export = ExportInstanceRequest {
            provider_id: "leaf-1".to_owned(),
            source_node: "node-1".to_owned(),
            target_node: "node-2".to_owned(),
            allocations: vec!["203.0.113.10:25565".to_owned()],
            credential: "token".to_owned(),
        };
        let decoded: ExportInstanceRequest =
            serde_json::from_value(serde_json::to_value(&export).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, export);

        let import = ImportInstanceRequest {
            provider_id: "leaf-1".to_owned(),
            source_node: "node-1".to_owned(),
            target_node: "node-2".to_owned(),
            allocations: Vec::new(),
            credential: "token".to_owned(),
            archive: b"archive".to_vec(),
        };
        let encoded = serde_json::to_value(&import).expect("encoded");
        assert_eq!(encoded["archive"], "YXJjaGl2ZQ==");
        let decoded: ImportInstanceRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, import);
    }

    #[test]
    fn a_restore_request_omits_absent_optional_fields() {
        let request: RestoreBackupRequest = serde_json::from_value(json!({
            "provider_id": "leaf-1",
            "archive": "/backups/backup-1.tar.gz",
            "truncate": true,
        }))
        .expect("decoded");
        assert_eq!(request.store, None);
        assert_eq!(request.url, None);
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert!(encoded.get("store").is_none());
        assert!(encoded.get("url").is_none());
    }
}
