//! Per-instance file operations and signed transfers.
//!
//! Paths travel as [`RootPath`], which normalizes them inside the instance
//! root and rejects traversal, so no provider is asked to touch a path outside
//! the server's filesystem. Failures carry a distinct [`FileError`] kind so the
//! panel can map them to the right HTTP status.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::transfer::{InstanceTransferGrant, TransferAction, TransferGrant};

use crate::kind::InstanceKind;
use crate::provider::{ExternalId, InstanceProvider, RecordingSink, spec};

/// The read limit a node applies when the panel does not name one.
pub const DEFAULT_READ_LIMIT_BYTES: u64 = 1024 * 1024;

/// The upload limit a node applies when the panel does not name one.
pub const DEFAULT_UPLOAD_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

/// What kind of entry a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
}

/// One entry inside an instance's root, as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// The canonical path, always starting with `/` and inside the root.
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

/// A file's bytes together with its metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    /// The file's bytes.
    pub content: Vec<u8>,
    /// The file's metadata.
    pub entry: FileEntry,
}

/// Why a file operation failed, in the distinct kinds the panel maps to HTTP.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    /// The path escapes the instance root or is malformed.
    #[error("invalid path: {0}")]
    InvalidPath(String),
    /// The permission text is not three or four octal digits.
    #[error("invalid permissions: {0}")]
    InvalidPermissions(String),
    /// The file or directory does not exist.
    #[error("file not found: {0}")]
    NotFound(String),
    /// An entry already exists at the destination.
    #[error("file already exists: {0}")]
    AlreadyExists(String),
    /// The node reports the entry as not editable.
    #[error("file is not editable: {0}")]
    NotEditable(String),
    /// The content exceeds the configured edit or upload limit.
    #[error("file too large: {0}")]
    TooLarge(String),
    /// The signed transfer token is missing, expired, or scoped to another action.
    #[error("transfer refused: {0}")]
    TransferRefused(String),
    /// The provider does not serve the operation.
    #[error("unsupported operation: {0}")]
    Unsupported(&'static str),
    /// The provider failed for another reason.
    #[error("{0}")]
    Provider(String),
}

/// A path normalized inside an instance's root.
///
/// The canonical form always starts with `/`; the root itself is `/`. Leading
/// slashes are stripped and `.` segments are dropped, and a `..` that would
/// climb above the root is rejected.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RootPath(String);

impl RootPath {
    /// Parse a path from the wire and confine it to the instance root.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::InvalidPath`] for a NUL byte or a path that escapes
    /// the root.
    pub fn parse(path: &str) -> Result<Self, FileError> {
        if path.contains('\0') {
            return Err(FileError::InvalidPath(path.to_owned()));
        }

        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(FileError::InvalidPath(path.to_owned()));
                    }
                }
                other => parts.push(other),
            }
        }

        let normalized = if parts.is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", parts.join("/"))
        };
        Ok(Self(normalized))
    }

    /// The instance root.
    #[must_use]
    pub fn root() -> Self {
        Self("/".to_owned())
    }

    /// The canonical path text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this path names the root.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.0 == "/"
    }

    /// The last path component, or `None` for the root.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        if self.is_root() {
            None
        } else {
            self.0.rsplit('/').next()
        }
    }

    /// The containing directory, or `None` for the root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        if self.is_root() {
            return None;
        }

        let parent =
            self.0.rsplit_once('/').map_or(
                "/",
                |(parent, _)| {
                    if parent.is_empty() { "/" } else { parent }
                },
            );
        Some(Self(parent.to_owned()))
    }

    /// Append a single path segment, rejecting separators and traversal.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::InvalidPath`] when `name` is blank, `.`, `..`, or
    /// contains a slash or NUL byte.
    pub fn join(&self, name: &str) -> Result<Self, FileError> {
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\0')
        {
            return Err(FileError::InvalidPath(name.to_owned()));
        }

        let joined = if self.is_root() {
            format!("/{name}")
        } else {
            format!("{}/{name}", self.0)
        };
        Ok(Self(joined))
    }
}

/// Validate octal permission text (`644` or `0644`).
///
/// # Errors
///
/// Returns [`FileError::InvalidPermissions`] unless the text is three or four
/// octal digits.
pub fn validate_permissions(permissions: &str) -> Result<(), FileError> {
    if permissions.len() < 3
        || permissions.len() > 4
        || !permissions.chars().all(|c| ('0'..='7').contains(&c))
    {
        return Err(FileError::InvalidPermissions(permissions.to_owned()));
    }
    Ok(())
}

/// Verifies panel-identity-signed file transfer tokens and enforces the node's
/// upload size limit.
pub struct TransferVerifier {
    verifying: pq_envelope::HybridVerifyingKey,
    node_id: String,
    clock: Arc<dyn Clock>,
    upload_limit_bytes: u64,
}

impl TransferVerifier {
    /// Build a verifier over the pinned panel signing key, this node's id, a
    /// clock, and the node's upload size limit. A zero limit falls back to the
    /// node default.
    #[must_use]
    pub fn new(
        verifying: pq_envelope::HybridVerifyingKey,
        node_id: impl Into<String>,
        clock: Arc<dyn Clock>,
        upload_limit_bytes: u64,
    ) -> Self {
        Self {
            verifying,
            node_id: node_id.into(),
            clock,
            upload_limit_bytes: if upload_limit_bytes == 0 {
                DEFAULT_UPLOAD_LIMIT_BYTES
            } else {
                upload_limit_bytes
            },
        }
    }

    /// Build a verifier that reads the host clock.
    #[must_use]
    pub fn system(
        verifying: pq_envelope::HybridVerifyingKey,
        node_id: impl Into<String>,
        upload_limit_bytes: u64,
    ) -> Self {
        Self::new(
            verifying,
            node_id,
            Arc::new(SystemClock),
            upload_limit_bytes,
        )
    }

    /// Verify a download token for one instance, path, and this node.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TransferRefused`] when the token is malformed,
    /// altered, expired, or scoped to another instance, path, action, or node.
    pub fn verify_download(
        &self,
        instance: &str,
        path: &RootPath,
        token: &str,
    ) -> Result<TransferGrant, FileError> {
        self.verify(instance, path, token, TransferAction::Download)
    }

    /// Verify an upload token for one instance, path, and this node.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TransferRefused`] when the token is malformed,
    /// altered, expired, or scoped to another instance, path, action, or node.
    pub fn verify_upload(
        &self,
        instance: &str,
        path: &RootPath,
        token: &str,
    ) -> Result<TransferGrant, FileError> {
        self.verify(instance, path, token, TransferAction::Upload)
    }

    /// Verify a transfer credential for one instance, source node, target
    /// node, and allocation set.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TransferRefused`] when the credential is
    /// malformed, altered, expired, or scoped to another transfer or node.
    pub fn verify_instance_transfer(
        &self,
        instance: &str,
        source_node: &str,
        target_node: &str,
        allocations: &[String],
        token: &str,
    ) -> Result<InstanceTransferGrant, FileError> {
        if self.node_id != source_node && self.node_id != target_node {
            return Err(FileError::TransferRefused(
                "the transfer credential does not name this node".to_owned(),
            ));
        }
        InstanceTransferGrant::verify_for(
            token,
            &self.verifying,
            self.clock.now(),
            instance,
            source_node,
            target_node,
            allocations,
        )
        .map_err(|_| {
            FileError::TransferRefused(
                "the transfer credential is invalid, expired, or scoped elsewhere".to_owned(),
            )
        })
    }

    fn verify(
        &self,
        instance: &str,
        path: &RootPath,
        token: &str,
        action: TransferAction,
    ) -> Result<TransferGrant, FileError> {
        let grant = TransferGrant::verify_for(
            token,
            &self.verifying,
            self.clock.now(),
            action,
            path.as_str(),
            &self.node_id,
        )
        .map_err(|_| {
            FileError::TransferRefused(
                "the transfer token is invalid, expired, or scoped elsewhere".to_owned(),
            )
        })?;
        if grant.instance() != instance {
            return Err(FileError::TransferRefused(
                "the transfer token names another instance".to_owned(),
            ));
        }
        Ok(grant)
    }

    /// Check an upload size against the node limit and any lower request
    /// limit, returning the effective limit in bytes.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TooLarge`] when `size` exceeds the effective limit.
    pub fn check_upload_size(&self, requested_limit: u64, size: u64) -> Result<u64, FileError> {
        check_upload_size(self.upload_limit_bytes, requested_limit, size)
    }
}

/// Check an upload size against a node limit and any lower requested limit,
/// returning the effective limit in bytes. A zero node limit uses
/// [`DEFAULT_UPLOAD_LIMIT_BYTES`].
///
/// # Errors
///
/// Returns [`FileError::TooLarge`] when `size` exceeds the effective limit.
pub fn check_upload_size(
    node_limit: u64,
    requested_limit: u64,
    size: u64,
) -> Result<u64, FileError> {
    let node_limit = if node_limit == 0 {
        DEFAULT_UPLOAD_LIMIT_BYTES
    } else {
        node_limit
    };
    let limit = if requested_limit == 0 {
        node_limit
    } else {
        requested_limit.min(node_limit)
    };
    if size > limit {
        return Err(FileError::TooLarge(format!(
            "{size} bytes is above the {limit} byte upload limit"
        )));
    }
    Ok(limit)
}

/// File operations a provider may serve.
#[async_trait]
pub trait FileProvider: Send + Sync {
    /// Whether the provider serves file operations.
    fn supports_files(&self) -> bool {
        false
    }

    /// List one directory.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing directory, or the
    /// provider's own failure.
    async fn list_files(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        Err(FileError::Unsupported("file list"))
    }

    /// Search recursively under a root for entries matching a pattern.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing root, or the provider's own
    /// failure.
    async fn search_files(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _pattern: &str,
    ) -> Result<Vec<FileEntry>, FileError> {
        Err(FileError::Unsupported("file search"))
    }

    /// Read a file, refusing content above the edit limit.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing file, or
    /// [`FileError::TooLarge`] when the file exceeds the limit.
    async fn read_file(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _max_bytes: u64,
    ) -> Result<FileContent, FileError> {
        Err(FileError::Unsupported("file read"))
    }

    /// Create or overwrite a file.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotEditable`] for an entry the node protects, or the
    /// provider's own failure.
    async fn write_file(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _content: &[u8],
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file write"))
    }

    /// Create a directory.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::AlreadyExists`] when the path is taken, or the
    /// provider's own failure.
    async fn create_directory(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file directory create"))
    }

    /// Rename or move an entry.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing source, or
    /// [`FileError::AlreadyExists`] when the destination is taken.
    async fn rename_file(
        &self,
        _id: &ExternalId,
        _source: &RootPath,
        _destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file rename"))
    }

    /// Copy an entry.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing source, or
    /// [`FileError::AlreadyExists`] when the destination is taken.
    async fn copy_file(
        &self,
        _id: &ExternalId,
        _source: &RootPath,
        _destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file copy"))
    }

    /// Delete exact paths or wildcard patterns, returning the expanded paths.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, or [`FileError::NotFound`] for an exact path that does not exist.
    async fn delete_files(
        &self,
        _id: &ExternalId,
        _paths: &[RootPath],
    ) -> Result<Vec<String>, FileError> {
        Err(FileError::Unsupported("file delete"))
    }

    /// Change an entry's permission bits.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing entry, or
    /// [`FileError::InvalidPermissions`] for malformed mode text.
    async fn chmod_file(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _permissions: &str,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file chmod"))
    }

    /// Compress entries into an archive.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing source, or
    /// [`FileError::AlreadyExists`] when the archive path is taken.
    async fn compress_files(
        &self,
        _id: &ExternalId,
        _destination: &RootPath,
        _sources: &[RootPath],
        _format: &str,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file compress"))
    }

    /// Decompress an archive into a directory.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::NotFound`] for a missing archive or destination, or
    /// [`FileError::AlreadyExists`] when an extracted entry already exists.
    async fn decompress_file(
        &self,
        _id: &ExternalId,
        _source: &RootPath,
        _destination: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        Err(FileError::Unsupported("file decompress"))
    }

    /// Download a URL into a chosen directory and file name.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::Unsupported`] when the provider does not serve
    /// files, [`FileError::InvalidPath`] for a malformed file name, or
    /// [`FileError::AlreadyExists`] when the destination is taken.
    async fn pull_file(
        &self,
        _id: &ExternalId,
        _url: &str,
        _directory: &RootPath,
        _filename: &str,
        _header: &str,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file pull"))
    }

    /// Download a file through a signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TransferRefused`] for an invalid token,
    /// [`FileError::NotFound`] for a missing file, or
    /// [`FileError::Unsupported`] when the provider does not serve files.
    async fn download_file(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _token: &str,
    ) -> Result<Vec<u8>, FileError> {
        Err(FileError::Unsupported("file download"))
    }

    /// Upload a file through a signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`FileError::TransferRefused`] for an invalid token,
    /// [`FileError::TooLarge`] above the upload limit, or
    /// [`FileError::Unsupported`] when the provider does not serve files.
    async fn upload_file(
        &self,
        _id: &ExternalId,
        _path: &RootPath,
        _content: &[u8],
        _token: &str,
        _max_bytes: u64,
    ) -> Result<FileEntry, FileError> {
        Err(FileError::Unsupported("file upload"))
    }
}

/// Run the [`FileProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_file_contract(
    build: impl Fn() -> (Arc<dyn InstanceProvider>, Arc<dyn FileProvider>),
    kind: InstanceKind,
) {
    let (instance, files) = build();
    let id = instance
        .create(spec(kind), Box::new(RecordingSink::default()))
        .await
        .expect("the contract provider creates an instance");

    if !files.supports_files() {
        let error = files
            .list_files(&id, &RootPath::root())
            .await
            .expect_err("an unsupported provider refuses file listing");
        assert!(matches!(error, FileError::Unsupported(_)), "{error}");
        return;
    }

    assert_read_write_and_limits(&files, &id).await;
    assert_directories_search_and_moves(&files, &id).await;
    assert_chmod_and_archives(&files, &id).await;
    assert_wildcards_pull_and_transfers(&files, &id).await;
}

async fn assert_read_write_and_limits(files: &Arc<dyn FileProvider>, id: &ExternalId) {
    let hello = RootPath::parse("/hello.txt").expect("a valid path");
    let written = files
        .write_file(id, &hello, b"hello world")
        .await
        .expect("writing a file");
    assert_eq!(written.path, "/hello.txt");
    assert_eq!(written.kind, FileKind::File);
    assert_eq!(written.size_bytes, 11);
    assert!(written.editable);

    let read = files
        .read_file(id, &hello, DEFAULT_READ_LIMIT_BYTES)
        .await
        .expect("reading the written file");
    assert_eq!(read.content, b"hello world");
    assert_eq!(read.entry.path, "/hello.txt");

    let missing = RootPath::parse("/missing.txt").expect("a valid path");
    let error = files
        .read_file(id, &missing, DEFAULT_READ_LIMIT_BYTES)
        .await
        .expect_err("a missing file is not found");
    assert!(matches!(error, FileError::NotFound(_)), "{error}");

    let error = files
        .read_file(id, &hello, 5)
        .await
        .expect_err("a file above the limit is refused");
    assert!(matches!(error, FileError::TooLarge(_)), "{error}");
}

async fn assert_directories_search_and_moves(files: &Arc<dyn FileProvider>, id: &ExternalId) {
    let root = RootPath::root();
    let directory = RootPath::parse("/dir").expect("a valid path");
    let created = files
        .create_directory(id, &directory)
        .await
        .expect("creating a directory");
    assert_eq!(created.kind, FileKind::Directory);
    let error = files
        .create_directory(id, &directory)
        .await
        .expect_err("an existing directory is refused");
    assert!(matches!(error, FileError::AlreadyExists(_)), "{error}");

    let nested = RootPath::parse("/dir/nested.txt").expect("a valid path");
    files
        .write_file(id, &nested, b"nested")
        .await
        .expect("writing inside the directory");
    let listed = files
        .list_files(id, &directory)
        .await
        .expect("listing the directory");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "nested.txt");
    assert_eq!(listed[0].path, "/dir/nested.txt");
    assert_eq!(listed[0].permissions, "644");

    let found = files
        .search_files(id, &root, "nested")
        .await
        .expect("searching from the root");
    assert!(found.iter().any(|entry| entry.path == "/dir/nested.txt"));

    let renamed = RootPath::parse("/dir/renamed.txt").expect("a valid path");
    files
        .rename_file(id, &nested, &renamed)
        .await
        .expect("renaming a file");
    let error = files
        .read_file(id, &nested, DEFAULT_READ_LIMIT_BYTES)
        .await
        .expect_err("the old name is gone");
    assert!(matches!(error, FileError::NotFound(_)), "{error}");
    let read = files
        .read_file(id, &renamed, DEFAULT_READ_LIMIT_BYTES)
        .await
        .expect("the new name exists");
    assert_eq!(read.content, b"nested");

    let copied = RootPath::parse("/dir/copied.txt").expect("a valid path");
    files
        .copy_file(id, &renamed, &copied)
        .await
        .expect("copying a file");
    let read = files
        .read_file(id, &copied, DEFAULT_READ_LIMIT_BYTES)
        .await
        .expect("the copy exists");
    assert_eq!(read.content, b"nested");
}

async fn assert_chmod_and_archives(files: &Arc<dyn FileProvider>, id: &ExternalId) {
    let directory = RootPath::parse("/dir").expect("a valid path");
    let copied = RootPath::parse("/dir/copied.txt").expect("a valid path");
    let chmodded = files
        .chmod_file(id, &copied, "600")
        .await
        .expect("changing the mode");
    assert_eq!(chmodded.permissions, "600");
    let listed = files
        .list_files(id, &directory)
        .await
        .expect("listing after chmod");
    let mode = listed
        .iter()
        .find(|entry| entry.name == "copied.txt")
        .expect("the copied file is listed")
        .permissions
        .clone();
    assert_eq!(mode, "600");

    let hello = RootPath::parse("/hello.txt").expect("a valid path");
    let archive = RootPath::parse("/bundle.tar.gz").expect("a valid path");
    let compressed = files
        .compress_files(id, &archive, &[hello, copied], "tar.gz")
        .await
        .expect("compressing files");
    assert_eq!(compressed.path, "/bundle.tar.gz");
    let out = RootPath::parse("/out").expect("a valid path");
    files
        .create_directory(id, &out)
        .await
        .expect("creating the destination");
    let extracted = files
        .decompress_file(id, &archive, &out)
        .await
        .expect("decompressing the archive");
    assert!(extracted.len() >= 2);
    for name in ["hello.txt", "copied.txt"] {
        let path = RootPath::parse(&format!("/out/{name}")).expect("a valid path");
        files
            .read_file(id, &path, DEFAULT_READ_LIMIT_BYTES)
            .await
            .expect("the extracted file exists");
    }
}

async fn assert_wildcards_pull_and_transfers(files: &Arc<dyn FileProvider>, id: &ExternalId) {
    let root = RootPath::root();
    let logs = RootPath::parse("/logs").expect("a valid path");
    files
        .create_directory(id, &logs)
        .await
        .expect("creating the logs directory");
    for name in ["a.log", "b.log", "keep.txt"] {
        let path = RootPath::parse(&format!("/logs/{name}")).expect("a valid path");
        files
            .write_file(id, &path, name.as_bytes())
            .await
            .expect("writing a log file");
    }
    let pattern = RootPath::parse("/logs/*.log").expect("a valid path");
    let deleted = files
        .delete_files(id, &[pattern])
        .await
        .expect("deleting the wildcard");
    assert_eq!(deleted.len(), 2);
    let remaining = files
        .list_files(id, &logs)
        .await
        .expect("listing the logs directory");
    assert_eq!(
        remaining
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["keep.txt"]
    );
    let error = files
        .delete_files(
            id,
            &[RootPath::parse("/logs/missing.txt").expect("a valid path")],
        )
        .await
        .expect_err("a missing path is refused");
    assert!(matches!(error, FileError::NotFound(_)), "{error}");

    let pulled = files
        .pull_file(id, "https://example.test/file.bin", &root, "pulled.bin", "")
        .await
        .expect("pulling a URL");
    assert_eq!(pulled.path, "/pulled.bin");

    let hello = RootPath::parse("/hello.txt").expect("a valid path");
    let error = files
        .download_file(id, &hello, "")
        .await
        .expect_err("a download needs a token");
    assert!(matches!(error, FileError::TransferRefused(_)), "{error}");

    let upload = RootPath::parse("/upload.txt").expect("a valid path");
    let uploaded = files
        .upload_file(id, &upload, b"signed body", "token-1", 1024)
        .await
        .expect("uploading a file");
    assert_eq!(uploaded.size_bytes, 11);
    let downloaded = files
        .download_file(id, &upload, "token-1")
        .await
        .expect("downloading the upload");
    assert_eq!(downloaded, b"signed body");

    let error = files
        .upload_file(
            id,
            &RootPath::parse("/big.bin").expect("a valid path"),
            b"0123456789",
            "token-1",
            4,
        )
        .await
        .expect_err("an oversized upload is refused");
    assert!(matches!(error, FileError::TooLarge(_)), "{error}");
}

#[cfg(test)]
mod transfer_tests {
    use std::sync::Arc;

    use leaf_kernel::clock::SystemClock;
    use leaf_kernel::id::ServerId;
    use leaf_kernel::transfer::{TransferAction, TransferSigner};
    use pq_envelope::{HybridSigningKey, HybridVerifyingKey, IdentityKeypair};

    use super::*;

    fn panel() -> (Arc<HybridSigningKey>, HybridVerifyingKey) {
        let identity = IdentityKeypair::generate().expect("panel identity");
        (
            Arc::new(identity.signing().clone()),
            identity.public().signing().clone(),
        )
    }

    fn verifier(verifying: HybridVerifyingKey, node_id: &str) -> TransferVerifier {
        TransferVerifier::system(verifying, node_id, 1024)
    }

    fn signer(signing: Arc<HybridSigningKey>, ttl_seconds: i64) -> TransferSigner {
        TransferSigner::new(signing, Arc::new(SystemClock), ttl_seconds)
    }

    #[allow(clippy::too_many_arguments)]
    fn token(
        signer: &TransferSigner,
        node: &str,
        instance: &str,
        path: &str,
        action: TransferAction,
    ) -> String {
        signer
            .mint(
                ServerId::new(),
                instance.to_owned(),
                node.to_owned(),
                path.to_owned(),
                action,
            )
            .expect("a panel-minted token")
            .0
    }

    #[test]
    fn a_panel_minted_download_token_is_verified_by_the_agent() {
        let (signing, verifying) = panel();
        let verifier = verifier(verifying, "node-1");
        let path = RootPath::parse("/world.zip").expect("a valid path");
        let token = token(
            &signer(signing, 900),
            "node-1",
            "instance-1",
            "/world.zip",
            TransferAction::Download,
        );

        let grant = verifier
            .verify_download("instance-1", &path, &token)
            .expect("the agent accepts a live download token");
        assert_eq!(grant.action(), TransferAction::Download);
        assert_eq!(grant.instance(), "instance-1");
        assert_eq!(grant.path(), "/world.zip");
        assert_eq!(grant.node(), "node-1");
    }

    #[test]
    fn an_expired_transfer_token_is_refused() {
        let (signing, verifying) = panel();
        let verifier = verifier(verifying, "node-1");
        let path = RootPath::parse("/world.zip").expect("a valid path");
        let expired = token(
            &signer(signing, 0),
            "node-1",
            "instance-1",
            "/world.zip",
            TransferAction::Download,
        );

        let error = verifier
            .verify_download("instance-1", &path, &expired)
            .expect_err("a token past its configured expiry is refused");
        assert!(matches!(error, FileError::TransferRefused(_)), "{error}");
    }

    #[test]
    fn a_token_is_refused_for_another_action_path_instance_or_node() {
        let (signing, verifying) = panel();
        let verifier = verifier(verifying, "node-1");
        let path = RootPath::parse("/world.zip").expect("a valid path");
        let upload = token(
            &signer(signing.clone(), 900),
            "node-1",
            "instance-1",
            "/world.zip",
            TransferAction::Upload,
        );
        let other_path = token(
            &signer(signing.clone(), 900),
            "node-1",
            "instance-1",
            "/other.zip",
            TransferAction::Download,
        );
        let other_instance = token(
            &signer(signing.clone(), 900),
            "node-1",
            "instance-2",
            "/world.zip",
            TransferAction::Download,
        );
        let other_node = token(
            &signer(signing, 900),
            "node-2",
            "instance-1",
            "/world.zip",
            TransferAction::Download,
        );

        for refused in [
            verifier.verify_download("instance-1", &path, &upload),
            verifier.verify_download("instance-1", &path, &other_path),
            verifier.verify_download("instance-1", &path, &other_instance),
            verifier.verify_download("instance-1", &path, &other_node),
        ] {
            let error = refused.expect_err("the token is scoped elsewhere");
            assert!(matches!(error, FileError::TransferRefused(_)), "{error}");
        }
    }

    #[test]
    fn an_altered_token_is_refused() {
        let (signing, verifying) = panel();
        let verifier = verifier(verifying, "node-1");
        let path = RootPath::parse("/world.zip").expect("a valid path");
        let token = token(
            &signer(signing, 900),
            "node-1",
            "instance-1",
            "/world.zip",
            TransferAction::Download,
        );
        let mut altered = token.into_bytes();
        let last = altered.last_mut().expect("a non-empty token");
        *last = if *last == b'A' { b'B' } else { b'A' };
        let altered = String::from_utf8(altered).expect("ascii");

        let error = verifier
            .verify_download("instance-1", &path, &altered)
            .expect_err("an altered signature is refused");
        assert!(matches!(error, FileError::TransferRefused(_)), "{error}");
    }

    #[test]
    fn a_transfer_credential_is_refused_for_a_foreign_node_pair() {
        let (signing, verifying) = panel();
        let signer = signer(signing, 900);
        let (credential, _) = signer
            .mint_instance_transfer(
                ServerId::new(),
                "instance-1".to_owned(),
                "node-a".to_owned(),
                "node-b".to_owned(),
                vec!["alloc-1".to_owned()],
            )
            .expect("minted");
        let source = verifier(verifying.clone(), "node-a");
        source
            .verify_instance_transfer(
                "instance-1",
                "node-a",
                "node-b",
                &["alloc-1".to_owned()],
                &credential,
            )
            .expect("the source node accepts its credential");
        let foreign = verifier(verifying, "node-c");
        let error = foreign
            .verify_instance_transfer(
                "instance-1",
                "node-a",
                "node-b",
                &["alloc-1".to_owned()],
                &credential,
            )
            .expect_err("a node outside the pair refuses the credential");
        assert!(matches!(error, FileError::TransferRefused(_)), "{error}");
    }

    #[test]
    fn uploads_are_capped_by_the_node_upload_limit() {
        let (_, verifying) = panel();
        let verifier = verifier(verifying, "node-1");

        assert_eq!(
            verifier
                .check_upload_size(0, 1024)
                .expect("a size at the node limit is accepted"),
            1024
        );
        assert_eq!(
            verifier
                .check_upload_size(512, 512)
                .expect("a lower request limit is honored"),
            512
        );
        for (requested, size) in [(0, 1025), (512, 513), (4096, 1025)] {
            let error = verifier
                .check_upload_size(requested, size)
                .expect_err("an oversized upload is refused");
            assert!(matches!(error, FileError::TooLarge(_)), "{error}");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_paths_are_normalized_inside_the_root() {
        assert_eq!(RootPath::parse("").expect("root").as_str(), "/");
        assert_eq!(RootPath::parse("/").expect("root").as_str(), "/");
        assert_eq!(
            RootPath::parse("/etc//./hosts")
                .expect("a valid path")
                .as_str(),
            "/etc/hosts"
        );
        assert_eq!(
            RootPath::parse("a/../b").expect("stays inside").as_str(),
            "/b"
        );
    }

    #[test]
    fn escaping_paths_are_rejected() {
        for path in ["../secret", "/a/../../secret", "..", "/.."] {
            let error = RootPath::parse(path).expect_err("an escaping path");
            assert!(matches!(error, FileError::InvalidPath(_)), "{error}");
        }
    }

    #[test]
    fn joining_a_segment_rejects_separators_and_traversal() {
        let root = RootPath::root();
        assert_eq!(root.join("file.txt").expect("a file").as_str(), "/file.txt");
        for name in ["", ".", "..", "a/b", "a\0b"] {
            assert!(
                matches!(root.join(name), Err(FileError::InvalidPath(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn permissions_must_be_octal_digits() {
        assert!(validate_permissions("644").is_ok());
        assert!(validate_permissions("0644").is_ok());
        assert!(matches!(
            validate_permissions("999"),
            Err(FileError::InvalidPermissions(_))
        ));
        assert!(matches!(
            validate_permissions("64"),
            Err(FileError::InvalidPermissions(_))
        ));
    }
}
