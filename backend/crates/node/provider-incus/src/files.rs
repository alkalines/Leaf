//! File operations on Incus instances through the daemon's file and exec APIs.
//!
//! The Incus file API moves bytes and directory listings, and exec runs the few
//! operations the API has no verb for (moving an entry and changing a mode).
//! Every path is a [`RootPath`], already normalized inside the instance root.

use std::io::{Read, Write};

use agent_core::files::{
    DEFAULT_READ_LIMIT_BYTES, DEFAULT_UPLOAD_LIMIT_BYTES, FileContent, FileEntry, FileError,
    FileKind, FileProvider, RootPath, validate_permissions,
};
use agent_core::provider::ExternalId;
use async_trait::async_trait;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde_json::Value;
use tar::{Archive, Builder, EntryType, Header};

use crate::api::{IncusError, IncusFileKind, IncusFileMeta};
use crate::provider::IncusProvider;

/// Downloads a URL for a remote file pull.
#[async_trait]
pub trait UrlFetcher: Send + Sync {
    /// Fetch `url`, sending `header` when it is not blank.
    ///
    /// # Errors
    ///
    /// Returns the failure text when the URL cannot be fetched.
    async fn fetch(&self, url: &str, header: &str) -> Result<Vec<u8>, String>;
}

/// The default fetcher: one HTTP GET through `reqwest`.
pub(crate) struct HttpFetcher;

#[async_trait]
impl UrlFetcher for HttpFetcher {
    async fn fetch(&self, url: &str, header: &str) -> Result<Vec<u8>, String> {
        #[cfg(unix)]
        {
            let client = reqwest::Client::new();
            let mut request = client.get(url);
            if !header.trim().is_empty() {
                let (name, value) = header
                    .split_once(':')
                    .ok_or_else(|| format!("malformed header: {header}"))?;
                request = request.header(name.trim(), value.trim());
            }
            let response = request.send().await.map_err(|error| error.to_string())?;
            let status = response.status();
            if !status.is_success() {
                return Err(format!("the server answered {status}"));
            }
            response
                .bytes()
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(|error| error.to_string())
        }
        #[cfg(not(unix))]
        {
            let _ = (url, header);
            Err("url fetch is unavailable on this platform".to_owned())
        }
    }
}

/// Turn an Incus failure into the file error the panel maps to HTTP.
fn file_error(error: &IncusError, path: &RootPath) -> FileError {
    match error {
        IncusError::Refused { status: 404, .. } => FileError::NotFound(path.as_str().to_owned()),
        IncusError::Refused { detail, .. } | IncusError::Transport(detail) => {
            FileError::Provider(detail.clone())
        }
    }
}

/// The agent's file kind for an Incus kind.
fn kind_of(kind: IncusFileKind) -> FileKind {
    match kind {
        IncusFileKind::File => FileKind::File,
        IncusFileKind::Directory => FileKind::Directory,
        IncusFileKind::Symlink => FileKind::Symlink,
    }
}

/// Normalize Incus' four-digit octal mode to the three-digit text the panel uses.
fn normalize_mode(mode: &str) -> String {
    let trimmed = mode.trim();
    if trimmed.len() == 4 && trimmed.starts_with('0') {
        trimmed[1..].to_owned()
    } else if trimmed.is_empty() {
        "644".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Format a mode as the four-digit octal text Incus' file API expects.
fn incus_mode(mode: &str) -> String {
    let normalized = normalize_mode(mode);
    if normalized.len() == 3 {
        format!("0{normalized}")
    } else {
        normalized
    }
}

/// The entry the panel reads for one path and its metadata.
fn entry_for(path: &RootPath, meta: &IncusFileMeta) -> FileEntry {
    FileEntry {
        path: path.as_str().to_owned(),
        name: path.name().unwrap_or("/").to_owned(),
        kind: kind_of(meta.kind),
        size_bytes: if meta.kind == IncusFileKind::Directory {
            0
        } else {
            meta.size_bytes
        },
        permissions: normalize_mode(&meta.mode),
        modified_at_unix_ms: meta.modified_at_unix_ms,
        editable: meta.kind == IncusFileKind::File,
    }
}

/// Read one entry's metadata, answering `None` when it does not exist.
async fn head(
    provider: &IncusProvider,
    instance: &str,
    path: &RootPath,
) -> Result<Option<IncusFileMeta>, FileError> {
    match provider.api().file_head(instance, path.as_str()).await {
        Ok(meta) => Ok(Some(meta)),
        Err(IncusError::Refused { status: 404, .. }) => Ok(None),
        Err(error) => Err(file_error(&error, path)),
    }
}

/// Read one entry's metadata, refusing a missing entry.
async fn require_head(
    provider: &IncusProvider,
    instance: &str,
    path: &RootPath,
) -> Result<IncusFileMeta, FileError> {
    head(provider, instance, path)
        .await?
        .ok_or_else(|| FileError::NotFound(path.as_str().to_owned()))
}

/// Refuse a path whose parent directory does not exist.
async fn ensure_parent(
    provider: &IncusProvider,
    instance: &str,
    path: &RootPath,
) -> Result<(), FileError> {
    let Some(parent) = path.parent() else {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    };
    if parent.is_root() {
        return Ok(());
    }
    match head(provider, instance, &parent).await? {
        Some(meta) if meta.kind == IncusFileKind::Directory => Ok(()),
        _ => Err(FileError::NotFound(parent.as_str().to_owned())),
    }
}

/// Run one command inside the instance and refuse a non-zero exit code.
async fn exec_checked(
    provider: &IncusProvider,
    instance: &str,
    command: &[String],
) -> Result<(), FileError> {
    let response = provider
        .api()
        .request(
            "POST",
            &format!("/instances/{instance}/exec"),
            Some(serde_json::json!({
                "command": command,
                "wait-for-websocket": false,
                "record-output": false,
                "interactive": false,
            })),
        )
        .await
        .map_err(|error| FileError::Provider(error.to_string()))?;
    let operation_id = response
        .get("operation")
        .and_then(Value::as_str)
        .and_then(|url| url.rsplit('/').next())
        .map(str::to_owned)
        .ok_or_else(|| FileError::Provider("the exec answer carries no operation".to_owned()))?;
    let operation = provider
        .api()
        .request("GET", &format!("/operations/{operation_id}"), None)
        .await
        .map_err(|error| FileError::Provider(error.to_string()))?;
    let metadata = operation
        .pointer("/metadata/metadata")
        .or_else(|| operation.pointer("/metadata"))
        .unwrap_or(&Value::Null);
    let code = metadata.get("return").and_then(Value::as_i64).unwrap_or(-1);
    if code == 0 {
        Ok(())
    } else {
        let program = command.first().map_or("command", String::as_str);
        Err(FileError::Provider(format!(
            "`{program}` failed with exit code {code}"
        )))
    }
}

/// Whether `candidate` is `base` or sits inside it.
fn is_within(base: &RootPath, candidate: &RootPath) -> bool {
    if base == candidate {
        return true;
    }
    candidate
        .as_str()
        .strip_prefix(&format!("{}/", base.as_str()))
        .is_some()
}

/// Match a `*`/`?` wildcard pattern against one entry name.
fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let (mut star, mut mark) = (None, 0);

    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            mark = t;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// Parse the names of a directory listing the file API answers.
///
/// Incus wraps directory listings in its sync envelope (`metadata` is the
/// array of names); a fake transport may return the array directly.
fn directory_names(body: &[u8]) -> Result<Vec<String>, FileError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|error| FileError::Provider(format!("unreadable directory listing: {error}")))?;
    let entries = value.get("metadata").unwrap_or(&value);
    let entries = entries.as_array().ok_or_else(|| {
        FileError::Provider("unreadable directory listing: expected an array".to_owned())
    })?;
    entries
        .iter()
        .map(|entry| {
            entry.as_str().map(str::to_owned).ok_or_else(|| {
                FileError::Provider("unreadable directory listing: expected names".to_owned())
            })
        })
        .collect()
}

/// One entry captured for an archive.
enum ArchiveEntry {
    /// A directory.
    Directory {
        /// Path inside the archive.
        path: String,
        /// Octal mode text.
        mode: String,
        /// Modification time in milliseconds.
        modified_at_unix_ms: i64,
    },
    /// A regular file.
    File {
        /// Path inside the archive.
        path: String,
        /// Octal mode text.
        mode: String,
        /// Modification time in milliseconds.
        modified_at_unix_ms: i64,
        /// File bytes.
        content: Vec<u8>,
    },
    /// A symbolic link.
    Symlink {
        /// Path inside the archive.
        path: String,
        /// The link target.
        target: String,
        /// Modification time in milliseconds.
        modified_at_unix_ms: i64,
    },
}

/// One entry read out of an archive.
struct ExtractedEntry {
    /// Path inside the instance root, normalized.
    path: RootPath,
    /// What kind of entry it is.
    kind: ExtractedKind,
    /// Octal mode text.
    mode: String,
}

/// What an archive entry carries.
enum ExtractedKind {
    /// A directory.
    Directory,
    /// A regular file.
    File { content: Vec<u8> },
    /// A symbolic link.
    Symlink { target: String },
}

/// Whether the requested archive format compresses with gzip.
fn gzip_requested(format: &str, destination: &RootPath) -> Result<bool, FileError> {
    match format {
        "" => Ok(!std::path::Path::new(destination.as_str())
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tar"))),
        "tar.gz" | "tgz" | "gz" => Ok(true),
        "tar" => Ok(false),
        _ => Err(FileError::Unsupported("file compress format")),
    }
}

/// Parse a three- or four-digit octal mode into its bits.
fn mode_bits(mode: &str) -> u32 {
    u32::from_str_radix(mode, 8).unwrap_or(0o644)
}

/// Build a tar or tar.gz archive from the captured entries.
fn build_archive(entries: &[ArchiveEntry], gzip: bool) -> Result<Vec<u8>, FileError> {
    let mut tar_bytes = Vec::new();
    {
        let mut builder = Builder::new(&mut tar_bytes);
        for entry in entries {
            let mut header = Header::new_gnu();
            match entry {
                ArchiveEntry::Directory {
                    path,
                    mode,
                    modified_at_unix_ms,
                } => {
                    header.set_entry_type(EntryType::Directory);
                    header.set_size(0);
                    header.set_mode(mode_bits(mode));
                    header.set_mtime(u64::try_from(modified_at_unix_ms / 1000).unwrap_or(0));
                    builder
                        .append_data(&mut header, path, std::io::empty())
                        .map_err(|error| FileError::Provider(error.to_string()))?;
                }
                ArchiveEntry::File {
                    path,
                    mode,
                    modified_at_unix_ms,
                    content,
                } => {
                    header.set_entry_type(EntryType::Regular);
                    header.set_size(u64::try_from(content.len()).unwrap_or(u64::MAX));
                    header.set_mode(mode_bits(mode));
                    header.set_mtime(u64::try_from(modified_at_unix_ms / 1000).unwrap_or(0));
                    builder
                        .append_data(&mut header, path, content.as_slice())
                        .map_err(|error| FileError::Provider(error.to_string()))?;
                }
                ArchiveEntry::Symlink {
                    path,
                    target,
                    modified_at_unix_ms,
                } => {
                    header.set_entry_type(EntryType::Symlink);
                    header.set_size(0);
                    header.set_mode(0o777);
                    header.set_mtime(u64::try_from(modified_at_unix_ms / 1000).unwrap_or(0));
                    header
                        .set_link_name(target)
                        .map_err(|error| FileError::Provider(error.to_string()))?;
                    builder
                        .append_data(&mut header, path, std::io::empty())
                        .map_err(|error| FileError::Provider(error.to_string()))?;
                }
            }
        }
        builder
            .finish()
            .map_err(|error| FileError::Provider(error.to_string()))?;
    }

    if gzip {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&tar_bytes)
            .map_err(|error| FileError::Provider(error.to_string()))?;
        encoder
            .finish()
            .map_err(|error| FileError::Provider(error.to_string()))
    } else {
        Ok(tar_bytes)
    }
}

/// Read the entries of a tar or tar.gz archive.
fn read_archive(bytes: &[u8]) -> Result<Vec<ExtractedEntry>, FileError> {
    let reader: Box<dyn Read + '_> = if bytes.starts_with(&[0x1f, 0x8b]) {
        Box::new(GzDecoder::new(bytes))
    } else {
        Box::new(bytes)
    };
    let mut archive = Archive::new(reader);
    let mut entries = Vec::new();
    for entry in archive
        .entries()
        .map_err(|error| FileError::Provider(error.to_string()))?
    {
        let mut entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
        let raw_path = entry
            .path()
            .map_err(|error| FileError::Provider(error.to_string()))?
            .to_string_lossy()
            .into_owned();
        let path = RootPath::parse(&raw_path)?;
        if path.is_root() {
            continue;
        }
        let mode = format!("{:03o}", entry.header().mode().unwrap_or(0o644) & 0o777);
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            entries.push(ExtractedEntry {
                path,
                kind: ExtractedKind::Directory,
                mode,
            });
        } else if entry_type.is_symlink() {
            let target = entry
                .link_name()
                .map_err(|error| FileError::Provider(error.to_string()))?
                .map_or_default(|target| target.to_string_lossy().into_owned());
            entries.push(ExtractedEntry {
                path,
                kind: ExtractedKind::Symlink { target },
                mode,
            });
        } else if entry_type.is_file() {
            let mut content = Vec::new();
            entry
                .read_to_end(&mut content)
                .map_err(|error| FileError::Provider(error.to_string()))?;
            entries.push(ExtractedEntry {
                path,
                kind: ExtractedKind::File { content },
                mode,
            });
        }
    }
    Ok(entries)
}

/// Join a normalized relative path under a base path.
fn join_from(base: &RootPath, relative: &RootPath) -> Result<RootPath, FileError> {
    let mut result = base.clone();
    for segment in relative
        .as_str()
        .split('/')
        .filter(|segment| !segment.is_empty())
    {
        result = result.join(segment)?;
    }
    Ok(result)
}

#[async_trait]
impl FileProvider for IncusProvider {
    fn supports_files(&self) -> bool {
        true
    }

    async fn list_files(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        let instance = IncusProvider::name_of(id);
        let (meta, body) = self
            .api()
            .file_get(&instance, path.as_str())
            .await
            .map_err(|error| file_error(&error, path))?;
        if meta.kind != IncusFileKind::Directory {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        let mut entries = Vec::new();
        for name in directory_names(&body)? {
            let Ok(child) = path.join(&name) else {
                continue;
            };
            let Some(child_meta) = head(self, &instance, &child).await? else {
                continue;
            };
            entries.push(entry_for(&child, &child_meta));
        }
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(entries)
    }

    async fn search_files(
        &self,
        id: &ExternalId,
        path: &RootPath,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, FileError> {
        let instance = IncusProvider::name_of(id);
        let meta = require_head(self, &instance, path).await?;
        if meta.kind != IncusFileKind::Directory {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        let mut matches = Vec::new();
        let mut pending = vec![path.clone()];
        while let Some(directory) = pending.pop() {
            for entry in self.list_files(id, &directory).await? {
                let entry_path = RootPath::parse(&entry.path)?;
                if entry.name.contains(pattern) || entry.path.contains(pattern) {
                    matches.push(entry.clone());
                }
                if entry.kind == FileKind::Directory {
                    pending.push(entry_path);
                }
            }
        }
        matches.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(matches)
    }

    async fn read_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        max_bytes: u64,
    ) -> Result<FileContent, FileError> {
        let instance = IncusProvider::name_of(id);
        let meta = require_head(self, &instance, path).await?;
        if meta.kind != IncusFileKind::File {
            return Err(FileError::Provider(format!(
                "{} is not a regular file",
                path.as_str()
            )));
        }
        let limit = if max_bytes == 0 {
            DEFAULT_READ_LIMIT_BYTES
        } else {
            max_bytes
        };
        if meta.size_bytes > limit {
            return Err(FileError::TooLarge(format!(
                "{} is {} bytes, above the {limit} byte limit",
                path.as_str(),
                meta.size_bytes
            )));
        }
        let (meta, content) = self
            .api()
            .file_get(&instance, path.as_str())
            .await
            .map_err(|error| file_error(&error, path))?;
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(FileError::TooLarge(format!(
                "{} is {size} bytes, above the {limit} byte limit",
                path.as_str()
            )));
        }
        Ok(FileContent {
            content,
            entry: entry_for(path, &meta),
        })
    }

    async fn write_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
    ) -> Result<FileEntry, FileError> {
        self.write_entry(&IncusProvider::name_of(id), path, content, "644")
            .await
    }

    async fn create_directory(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::AlreadyExists("/".to_owned()));
        }
        let instance = IncusProvider::name_of(id);
        if head(self, &instance, path).await?.is_some() {
            return Err(FileError::AlreadyExists(path.as_str().to_owned()));
        }
        ensure_parent(self, &instance, path).await?;
        self.api()
            .file_mkdir(&instance, path.as_str(), "0755")
            .await
            .map_err(|error| file_error(&error, path))?;
        let meta = require_head(self, &instance, path).await?;
        Ok(entry_for(path, &meta))
    }

    async fn rename_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if source.is_root() || destination.is_root() {
            return Err(FileError::InvalidPath(format!(
                "{} -> {}",
                source.as_str(),
                destination.as_str()
            )));
        }
        let instance = IncusProvider::name_of(id);
        require_head(self, &instance, source).await?;
        if head(self, &instance, destination).await?.is_some() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(self, &instance, destination).await?;
        exec_checked(
            self,
            &instance,
            &[
                "mv".to_owned(),
                source.as_str().to_owned(),
                destination.as_str().to_owned(),
            ],
        )
        .await?;
        let meta = require_head(self, &instance, destination).await?;
        Ok(entry_for(destination, &meta))
    }

    async fn copy_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if source.is_root() || destination.is_root() || is_within(source, destination) {
            return Err(FileError::InvalidPath(format!(
                "{} -> {}",
                source.as_str(),
                destination.as_str()
            )));
        }
        let instance = IncusProvider::name_of(id);
        let meta = require_head(self, &instance, source).await?;
        if head(self, &instance, destination).await?.is_some() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(self, &instance, destination).await?;
        self.copy_tree(&instance, source, destination, &meta)
            .await?;
        let meta = require_head(self, &instance, destination).await?;
        Ok(entry_for(destination, &meta))
    }

    async fn delete_files(
        &self,
        id: &ExternalId,
        paths: &[RootPath],
    ) -> Result<Vec<String>, FileError> {
        let instance = IncusProvider::name_of(id);
        let mut targets: Vec<RootPath> = Vec::new();
        for path in paths {
            if path.is_root() {
                return Err(FileError::InvalidPath(path.as_str().to_owned()));
            }
            let text = path.as_str();
            if text.contains('*') || text.contains('?') {
                let Some(parent) = path.parent() else {
                    continue;
                };
                let pattern = path.name().unwrap_or("");
                for entry in self.list_files(id, &parent).await? {
                    if glob_match(pattern, &entry.name) {
                        targets.push(RootPath::parse(&entry.path)?);
                    }
                }
            } else if head(self, &instance, path).await?.is_some() {
                targets.push(path.clone());
            } else {
                return Err(FileError::NotFound(path.as_str().to_owned()));
            }
        }
        let mut deleted = Vec::new();
        for target in targets {
            if deleted.contains(&target.as_str().to_owned()) {
                continue;
            }
            self.api()
                .file_delete(&instance, target.as_str())
                .await
                .map_err(|error| file_error(&error, &target))?;
            deleted.push(target.as_str().to_owned());
        }
        Ok(deleted)
    }

    async fn chmod_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        permissions: &str,
    ) -> Result<FileEntry, FileError> {
        validate_permissions(permissions)?;
        let instance = IncusProvider::name_of(id);
        require_head(self, &instance, path).await?;
        exec_checked(
            self,
            &instance,
            &[
                "chmod".to_owned(),
                normalize_mode(permissions),
                path.as_str().to_owned(),
            ],
        )
        .await?;
        let meta = require_head(self, &instance, path).await?;
        Ok(entry_for(path, &meta))
    }

    async fn compress_files(
        &self,
        id: &ExternalId,
        destination: &RootPath,
        sources: &[RootPath],
        format: &str,
    ) -> Result<FileEntry, FileError> {
        if destination.is_root() {
            return Err(FileError::InvalidPath(destination.as_str().to_owned()));
        }
        if sources.is_empty() {
            return Err(FileError::Provider("no files to compress".to_owned()));
        }
        let instance = IncusProvider::name_of(id);
        if head(self, &instance, destination).await?.is_some() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(self, &instance, destination).await?;
        let gzip = gzip_requested(format, destination)?;
        let mut entries = Vec::new();
        for source in sources {
            let Some(name) = source.name() else {
                return Err(FileError::InvalidPath(source.as_str().to_owned()));
            };
            self.collect_archive(&instance, source, name.to_owned(), &mut entries)
                .await?;
        }
        if entries.is_empty() {
            return Err(FileError::Provider("no files to compress".to_owned()));
        }
        let archive = build_archive(&entries, gzip)?;
        self.api()
            .file_write(&instance, destination.as_str(), &archive, "0644")
            .await
            .map_err(|error| file_error(&error, destination))?;
        let meta = require_head(self, &instance, destination).await?;
        Ok(entry_for(destination, &meta))
    }

    async fn decompress_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        let instance = IncusProvider::name_of(id);
        let source_meta = require_head(self, &instance, source).await?;
        if source_meta.kind != IncusFileKind::File {
            return Err(FileError::NotFound(source.as_str().to_owned()));
        }
        let destination_meta = require_head(self, &instance, destination).await?;
        if destination_meta.kind != IncusFileKind::Directory {
            return Err(FileError::NotFound(destination.as_str().to_owned()));
        }
        let (_, bytes) = self
            .api()
            .file_get(&instance, source.as_str())
            .await
            .map_err(|error| file_error(&error, source))?;
        let mut created = Vec::new();
        for entry in read_archive(&bytes)? {
            let target = join_from(destination, &entry.path)?;
            if let Some(existing) = head(self, &instance, &target).await? {
                if entry_is_directory(&entry.kind) && existing.kind == IncusFileKind::Directory {
                    continue;
                }
                return Err(FileError::AlreadyExists(target.as_str().to_owned()));
            }
            match entry.kind {
                ExtractedKind::Directory => {
                    self.api()
                        .file_mkdir(&instance, target.as_str(), &incus_mode(&entry.mode))
                        .await
                        .map_err(|error| file_error(&error, &target))?;
                }
                ExtractedKind::File { content } => {
                    ensure_parent(self, &instance, &target).await?;
                    self.api()
                        .file_write(
                            &instance,
                            target.as_str(),
                            &content,
                            &incus_mode(&entry.mode),
                        )
                        .await
                        .map_err(|error| file_error(&error, &target))?;
                }
                ExtractedKind::Symlink { target: link } => {
                    ensure_parent(self, &instance, &target).await?;
                    self.api()
                        .file_symlink(&instance, target.as_str(), &link)
                        .await
                        .map_err(|error| file_error(&error, &target))?;
                }
            }
            let meta = require_head(self, &instance, &target).await?;
            created.push(entry_for(&target, &meta));
        }
        Ok(created)
    }

    async fn pull_file(
        &self,
        id: &ExternalId,
        url: &str,
        directory: &RootPath,
        filename: &str,
        header: &str,
    ) -> Result<FileEntry, FileError> {
        let instance = IncusProvider::name_of(id);
        let directory_meta = require_head(self, &instance, directory).await?;
        if directory_meta.kind != IncusFileKind::Directory {
            return Err(FileError::NotFound(directory.as_str().to_owned()));
        }
        let target = directory.join(filename)?;
        if head(self, &instance, &target).await?.is_some() {
            return Err(FileError::AlreadyExists(target.as_str().to_owned()));
        }
        let content = self
            .fetcher()
            .fetch(url, header)
            .await
            .map_err(FileError::Provider)?;
        self.api()
            .file_write(&instance, target.as_str(), &content, "0644")
            .await
            .map_err(|error| file_error(&error, &target))?;
        let meta = require_head(self, &instance, &target).await?;
        Ok(entry_for(&target, &meta))
    }

    async fn download_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        token: &str,
    ) -> Result<Vec<u8>, FileError> {
        if token.trim().is_empty() {
            return Err(FileError::TransferRefused("missing token".to_owned()));
        }
        let instance = IncusProvider::name_of(id);
        let meta = require_head(self, &instance, path).await?;
        if meta.kind != IncusFileKind::File {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        let (_, content) = self
            .api()
            .file_get(&instance, path.as_str())
            .await
            .map_err(|error| file_error(&error, path))?;
        Ok(content)
    }

    async fn upload_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
        token: &str,
        max_bytes: u64,
    ) -> Result<FileEntry, FileError> {
        if token.trim().is_empty() {
            return Err(FileError::TransferRefused("missing token".to_owned()));
        }
        let limit = if max_bytes == 0 {
            DEFAULT_UPLOAD_LIMIT_BYTES
        } else {
            max_bytes
        };
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(FileError::TooLarge(format!(
                "{} bytes is above the {limit} byte upload limit",
                content.len()
            )));
        }
        self.write_entry(&IncusProvider::name_of(id), path, content, "644")
            .await
    }
}

/// Whether an extracted entry is a directory.
fn entry_is_directory(kind: &ExtractedKind) -> bool {
    matches!(kind, ExtractedKind::Directory)
}

impl IncusProvider {
    /// Create or overwrite a file, preserving an existing file's mode.
    async fn write_entry(
        &self,
        instance: &str,
        path: &RootPath,
        content: &[u8],
        default_mode: &str,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::InvalidPath(path.as_str().to_owned()));
        }
        ensure_parent(self, instance, path).await?;
        let mode = match head(self, instance, path).await? {
            Some(meta) if meta.kind == IncusFileKind::Directory => {
                return Err(FileError::AlreadyExists(path.as_str().to_owned()));
            }
            Some(meta) if meta.kind == IncusFileKind::Symlink => {
                return Err(FileError::NotEditable(path.as_str().to_owned()));
            }
            Some(meta) => incus_mode(&meta.mode),
            None => incus_mode(default_mode),
        };
        self.api()
            .file_write(instance, path.as_str(), content, &mode)
            .await
            .map_err(|error| file_error(&error, path))?;
        let meta = require_head(self, instance, path).await?;
        Ok(entry_for(path, &meta))
    }

    /// Copy one entry and its contents through the file API.
    async fn copy_tree(
        &self,
        instance: &str,
        source: &RootPath,
        destination: &RootPath,
        meta: &IncusFileMeta,
    ) -> Result<(), FileError> {
        match meta.kind {
            IncusFileKind::File => {
                let (_, content) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                self.api()
                    .file_write(
                        instance,
                        destination.as_str(),
                        &content,
                        &incus_mode(&meta.mode),
                    )
                    .await
                    .map_err(|error| file_error(&error, destination))
            }
            IncusFileKind::Symlink => {
                let (_, target) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                let target = String::from_utf8_lossy(&target).into_owned();
                self.api()
                    .file_symlink(instance, destination.as_str(), &target)
                    .await
                    .map_err(|error| file_error(&error, destination))
            }
            IncusFileKind::Directory => {
                self.api()
                    .file_mkdir(instance, destination.as_str(), &incus_mode(&meta.mode))
                    .await
                    .map_err(|error| file_error(&error, destination))?;
                let (_, body) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                for name in directory_names(&body)? {
                    let Ok(child_source) = source.join(&name) else {
                        continue;
                    };
                    let child_destination = destination.join(&name)?;
                    let child_meta = require_head(self, instance, &child_source).await?;
                    Box::pin(self.copy_tree(
                        instance,
                        &child_source,
                        &child_destination,
                        &child_meta,
                    ))
                    .await?;
                }
                Ok(())
            }
        }
    }

    /// Capture one entry and its contents for an archive.
    async fn collect_archive(
        &self,
        instance: &str,
        source: &RootPath,
        archive_path: String,
        entries: &mut Vec<ArchiveEntry>,
    ) -> Result<(), FileError> {
        let meta = require_head(self, instance, source).await?;
        match meta.kind {
            IncusFileKind::File => {
                let (_, content) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                entries.push(ArchiveEntry::File {
                    path: archive_path,
                    mode: normalize_mode(&meta.mode),
                    modified_at_unix_ms: meta.modified_at_unix_ms,
                    content,
                });
                Ok(())
            }
            IncusFileKind::Symlink => {
                let (_, target) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                entries.push(ArchiveEntry::Symlink {
                    path: archive_path,
                    target: String::from_utf8_lossy(&target).into_owned(),
                    modified_at_unix_ms: meta.modified_at_unix_ms,
                });
                Ok(())
            }
            IncusFileKind::Directory => {
                entries.push(ArchiveEntry::Directory {
                    path: archive_path.clone(),
                    mode: normalize_mode(&meta.mode),
                    modified_at_unix_ms: meta.modified_at_unix_ms,
                });
                let (_, body) = self
                    .api()
                    .file_get(instance, source.as_str())
                    .await
                    .map_err(|error| file_error(&error, source))?;
                for name in directory_names(&body)? {
                    let Ok(child) = source.join(&name) else {
                        continue;
                    };
                    Box::pin(self.collect_archive(
                        instance,
                        &child,
                        format!("{archive_path}/{name}"),
                        entries,
                    ))
                    .await?;
                }
                Ok(())
            }
        }
    }
}
