//! File manager payloads and the signed-transfer requests.

use serde::{Deserialize, Serialize};

use crate::bytes;

/// What kind of entry a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
}

/// One entry inside an instance's root. Paths always start with `/` and are
/// resolved inside that root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The canonical path.
    pub path: String,
    /// The last path component.
    pub name: String,
    /// The entry kind.
    pub kind: FileKind,
    /// Size in bytes; zero for directories.
    pub size_bytes: u64,
    /// Octal permission text, for example `644`.
    pub permissions: String,
    /// Modification time in milliseconds since the Unix epoch.
    pub modified_at_unix_ms: i64,
    /// Whether the node lets the file manager overwrite this entry.
    pub editable: bool,
}

/// Request to list one directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFilesRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The directory path.
    pub path: String,
}

/// The entries of one directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFilesResponse {
    /// The entries.
    pub entries: Vec<FileEntry>,
}

/// Request to search under a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFilesRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The directory to search under.
    pub path: String,
    /// The pattern to match.
    pub pattern: String,
}

/// The matching entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFilesResponse {
    /// The matches.
    pub entries: Vec<FileEntry>,
}

/// Request to read one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The file path.
    pub path: String,
    /// The configured edit limit in bytes; zero uses the node default.
    #[serde(default)]
    pub max_bytes: u64,
}

/// A file's bytes and metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFileResponse {
    /// The file's bytes, base64-encoded.
    #[serde(with = "bytes")]
    pub content: Vec<u8>,
    /// The file's metadata.
    pub entry: FileEntry,
}

/// Request to create or overwrite a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The file path.
    pub path: String,
    /// The bytes to write, base64-encoded.
    #[serde(with = "bytes")]
    pub content: Vec<u8>,
}

/// A single file entry answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntryResponse {
    /// The affected entry.
    pub entry: FileEntry,
}

/// Request to create a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateDirectoryRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The directory path.
    pub path: String,
}

/// Request to rename or move an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The source path.
    pub source: String,
    /// The destination path.
    pub destination: String,
}

/// Request to copy an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The source path.
    pub source: String,
    /// The destination path.
    pub destination: String,
}

/// Request to delete exact paths or wildcard patterns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteFilesRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The paths or patterns.
    pub paths: Vec<String>,
}

/// The paths that were deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteFilesResponse {
    /// The expanded deleted paths.
    pub deleted: Vec<String>,
}

/// Request to change an entry's permission bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChmodFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The entry path.
    pub path: String,
    /// Octal permission text, for example `644`.
    pub permissions: String,
}

/// Request to compress entries into an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompressFilesRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The archive destination path.
    pub destination: String,
    /// The entries to include.
    pub sources: Vec<String>,
    /// The archive format; empty lets the provider pick from the destination.
    #[serde(default)]
    pub format: String,
}

/// Request to decompress an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecompressFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The archive path.
    pub source: String,
    /// The destination directory.
    pub destination: String,
}

/// The entries an archive decompressed into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecompressFileResponse {
    /// The extracted entries.
    pub entries: Vec<FileEntry>,
}

/// Request to pull a remote file into an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The remote URL.
    pub url: String,
    /// The destination directory.
    pub directory: String,
    /// The destination filename.
    pub filename: String,
    /// An optional HTTP header sent with the pull request.
    #[serde(default)]
    pub header: String,
}

/// A signed download request; the token is minted by the panel and verified by
/// the agent before the filesystem is touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The file path.
    pub path: String,
    /// The signed transfer token.
    pub token: String,
}

/// A signed download answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadFileResponse {
    /// The file's bytes, base64-encoded.
    #[serde(with = "bytes")]
    pub content: Vec<u8>,
    /// The file's metadata.
    pub entry: FileEntry,
}

/// A signed upload request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadFileRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The file path.
    pub path: String,
    /// The signed transfer token.
    pub token: String,
    /// The bytes to write, base64-encoded.
    #[serde(with = "bytes")]
    pub content: Vec<u8>,
    /// The node's upload size limit in bytes; zero uses the node default.
    #[serde(default)]
    pub max_bytes: u64,
}

/// A signed upload answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadFileResponse {
    /// The written entry.
    pub entry: FileEntry,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry() -> FileEntry {
        FileEntry {
            path: "/server.properties".to_owned(),
            name: "server.properties".to_owned(),
            kind: FileKind::File,
            size_bytes: 12,
            permissions: "644".to_owned(),
            modified_at_unix_ms: 1_700_000_000_000,
            editable: true,
        }
    }

    #[test]
    fn file_entries_round_trip() {
        let response = ListFilesResponse {
            entries: vec![entry()],
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert_eq!(encoded["entries"][0]["kind"], "file");
        assert_eq!(encoded["entries"][0]["editable"], true);
        let decoded: ListFilesResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);
    }

    #[test]
    fn file_bytes_travel_as_base64_strings() {
        let write = WriteFileRequest {
            provider_id: "leaf-1".to_owned(),
            path: "/hello.txt".to_owned(),
            content: b"hello".to_vec(),
        };
        let encoded = serde_json::to_value(&write).expect("encoded");
        assert_eq!(encoded["content"], "aGVsbG8=");
        let decoded: WriteFileRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, write);

        let read = ReadFileResponse {
            content: b"hello".to_vec(),
            entry: entry(),
        };
        let decoded: ReadFileResponse =
            serde_json::from_value(serde_json::to_value(&read).expect("encoded")).expect("decoded");
        assert_eq!(decoded, read);
    }

    #[test]
    fn signed_transfer_requests_round_trip() {
        let download = DownloadFileRequest {
            provider_id: "leaf-1".to_owned(),
            path: "/server.properties".to_owned(),
            token: "signed".to_owned(),
        };
        let decoded: DownloadFileRequest =
            serde_json::from_value(serde_json::to_value(&download).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, download);

        let upload = UploadFileRequest {
            provider_id: "leaf-1".to_owned(),
            path: "/server.properties".to_owned(),
            token: "signed".to_owned(),
            content: b"motd=hi\n".to_vec(),
            max_bytes: 1024,
        };
        let decoded: UploadFileRequest =
            serde_json::from_value(serde_json::to_value(&upload).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, upload);
    }

    #[test]
    fn file_operation_requests_round_trip() {
        let rename = RenameFileRequest {
            provider_id: "leaf-1".to_owned(),
            source: "/a".to_owned(),
            destination: "/b".to_owned(),
        };
        let decoded: RenameFileRequest =
            serde_json::from_value(serde_json::to_value(&rename).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, rename);

        let delete = DeleteFilesResponse {
            deleted: vec!["/a".to_owned(), "/b".to_owned()],
        };
        assert_eq!(
            serde_json::to_value(&delete).expect("encoded"),
            json!({ "deleted": ["/a", "/b"] })
        );

        let pull = PullFileRequest {
            provider_id: "leaf-1".to_owned(),
            url: "https://example.invalid/file".to_owned(),
            directory: "/".to_owned(),
            filename: "file".to_owned(),
            header: "Authorization: Bearer x".to_owned(),
        };
        let decoded: PullFileRequest =
            serde_json::from_value(serde_json::to_value(&pull).expect("encoded")).expect("decoded");
        assert_eq!(decoded, pull);
    }
}
