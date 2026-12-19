//! File operations on a Wings server's base directory.
//!
//! Wings keeps each game server under `<data>/<uuid>`. The provider operates on
//! that directory directly on the node, confined to the server's root: every
//! [`RootPath`] is normalized inside it, and symlinks that would leave it are
//! refused.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use agent_core::files::{
    DEFAULT_READ_LIMIT_BYTES, DEFAULT_UPLOAD_LIMIT_BYTES, FileContent, FileEntry, FileError,
    FileKind, FileProvider, RootPath, validate_permissions,
};
use agent_core::provider::ExternalId;
use async_trait::async_trait;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use tar::{Archive, Builder, EntryType, Header};

use crate::provider::WingsProvider;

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
}

/// The path inside the server root, without the leading slash.
fn relative(path: &RootPath) -> &str {
    path.as_str().trim_start_matches('/')
}

/// Turn a filesystem failure into the file error the panel maps to HTTP.
fn io_error(path: &RootPath, error: &io::Error) -> FileError {
    match error.kind() {
        io::ErrorKind::NotFound => FileError::NotFound(path.as_str().to_owned()),
        io::ErrorKind::AlreadyExists => FileError::AlreadyExists(path.as_str().to_owned()),
        io::ErrorKind::PermissionDenied => FileError::NotEditable(path.as_str().to_owned()),
        _ => FileError::Provider(error.to_string()),
    }
}

/// The canonical root directory for one server.
fn resolve_root(provider: &WingsProvider, id: &ExternalId) -> Result<PathBuf, FileError> {
    let root = provider.server_root(id);
    match fs::canonicalize(&root) {
        Ok(canonical) => Ok(canonical),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(FileError::NotFound("/".to_owned()))
        }
        Err(error) => Err(FileError::Provider(error.to_string())),
    }
}

/// Resolve an existing entry, refusing a symlink that leaves the server root.
fn resolve_existing(root: &Path, path: &RootPath) -> Result<PathBuf, FileError> {
    let lexical = root.join(relative(path));
    fs::symlink_metadata(&lexical).map_err(|error| io_error(path, &error))?;
    let canonical = fs::canonicalize(&lexical).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            FileError::NotFound(path.as_str().to_owned())
        } else {
            FileError::Provider(error.to_string())
        }
    })?;
    if !canonical.starts_with(root) {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    }
    Ok(lexical)
}

/// Resolve the parent directory and the entry path below it.
fn resolve_parent(root: &Path, path: &RootPath) -> Result<PathBuf, FileError> {
    let Some(parent) = path.parent() else {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    };
    let parent_lexical = root.join(relative(&parent));
    let parent_canonical = fs::canonicalize(&parent_lexical).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            FileError::NotFound(parent.as_str().to_owned())
        } else {
            FileError::Provider(error.to_string())
        }
    })?;
    if !parent_canonical.starts_with(root) {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    }
    let name = path
        .name()
        .ok_or_else(|| FileError::InvalidPath(path.as_str().to_owned()))?;
    Ok(parent_canonical.join(name))
}

/// Resolve a path that is about to be created or written.
fn resolve_write(root: &Path, path: &RootPath) -> Result<PathBuf, FileError> {
    if path.is_root() {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    }
    let target = resolve_parent(root, path)?;
    if fs::symlink_metadata(&target).is_ok() {
        let canonical = fs::canonicalize(&target).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                FileError::NotFound(path.as_str().to_owned())
            } else {
                FileError::Provider(error.to_string())
            }
        })?;
        if !canonical.starts_with(root) {
            return Err(FileError::InvalidPath(path.as_str().to_owned()));
        }
    }
    Ok(target)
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

/// The modification time of an entry in milliseconds since the Unix epoch.
fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The three-digit octal permission text for an entry.
#[cfg(unix)]
fn permissions_of(meta: &fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;

    format!("{:03o}", meta.permissions().mode() & 0o777)
}

/// The permission text for an entry on hosts without Unix modes.
#[cfg(not(unix))]
fn permissions_of(meta: &fs::Metadata) -> String {
    if meta.permissions().readonly() {
        "444".to_owned()
    } else {
        "644".to_owned()
    }
}

/// Set an entry's mode from octal text.
#[cfg(unix)]
fn set_mode(path: &Path, mode: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let bits = u32::from_str_radix(mode, 8).unwrap_or(0o644);
    fs::set_permissions(path, fs::Permissions::from_mode(bits))
}

/// Set an entry's mode on hosts without Unix modes.
#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the Unix implementation returns the filesystem error"
)]
fn set_mode(_path: &Path, _mode: &str) -> io::Result<()> {
    Ok(())
}

/// Build the panel's entry for a path and its metadata.
fn metadata_entry(path: &RootPath, meta: &fs::Metadata) -> FileEntry {
    let kind = if meta.file_type().is_symlink() {
        FileKind::Symlink
    } else if meta.is_dir() {
        FileKind::Directory
    } else {
        FileKind::File
    };
    FileEntry {
        path: path.as_str().to_owned(),
        name: path.name().unwrap_or("/").to_owned(),
        kind,
        size_bytes: if kind == FileKind::Directory {
            0
        } else {
            meta.len()
        },
        permissions: permissions_of(meta),
        modified_at_unix_ms: modified_ms(meta),
        editable: kind == FileKind::File,
    }
}

/// Remove one entry without following a symbolic link.
fn remove_entry(path: &Path, logical: &RootPath) -> Result<(), FileError> {
    let meta = fs::symlink_metadata(path).map_err(|error| io_error(logical, &error))?;
    if meta.is_dir() {
        fs::remove_dir_all(path).map_err(|error| io_error(logical, &error))
    } else {
        fs::remove_file(path).map_err(|error| io_error(logical, &error))
    }
}

/// Create a directory and its missing parents below the server root.
fn ensure_directory(root: &Path, path: &RootPath) -> Result<(), FileError> {
    if path.is_root() {
        return Ok(());
    }
    let parent = path
        .parent()
        .ok_or_else(|| FileError::InvalidPath(path.as_str().to_owned()))?;
    ensure_directory(root, &parent)?;
    let target = resolve_write(root, path)?;
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(FileError::AlreadyExists(path.as_str().to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&target).map_err(|error| io_error(path, &error))?;
            set_mode(&target, "755").map_err(|error| io_error(path, &error))?;
            Ok(())
        }
        Err(error) => Err(io_error(path, &error)),
    }
}

/// Copy one entry and its contents.
fn copy_tree(source: &Path, destination: &Path, path: &RootPath) -> Result<(), FileError> {
    let meta = fs::symlink_metadata(source).map_err(|error| io_error(path, &error))?;
    if meta.file_type().is_symlink() {
        return copy_symlink(source, destination, path);
    }
    if meta.is_dir() {
        fs::create_dir(destination).map_err(|error| io_error(path, &error))?;
        set_mode(destination, &permissions_of(&meta)).map_err(|error| io_error(path, &error))?;
        for entry in fs::read_dir(source).map_err(|error| io_error(path, &error))? {
            let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Ok(child) = path.join(name) else {
                continue;
            };
            copy_tree(&entry.path(), &destination.join(name), &child)?;
        }
        return Ok(());
    }
    fs::copy(source, destination).map_err(|error| io_error(path, &error))?;
    Ok(())
}

/// Copy one symbolic link.
#[cfg(unix)]
fn copy_symlink(source: &Path, destination: &Path, path: &RootPath) -> Result<(), FileError> {
    use std::os::unix::fs::symlink;

    let target = fs::read_link(source).map_err(|error| io_error(path, &error))?;
    symlink(target, destination).map_err(|error| io_error(path, &error))
}

/// Copy one symbolic link on hosts without Unix symlinks.
#[cfg(not(unix))]
fn copy_symlink(_source: &Path, _destination: &Path, path: &RootPath) -> Result<(), FileError> {
    Err(FileError::Provider(format!(
        "{} is a symbolic link, which this host cannot copy",
        path.as_str()
    )))
}

/// Create one symbolic link.
#[cfg(unix)]
fn create_symlink(target: &str, destination: &Path, path: &RootPath) -> Result<(), FileError> {
    use std::os::unix::fs::symlink;

    symlink(target, destination).map_err(|error| io_error(path, &error))
}

/// Create one symbolic link on hosts without Unix symlinks.
#[cfg(not(unix))]
fn create_symlink(_target: &str, _destination: &Path, path: &RootPath) -> Result<(), FileError> {
    Err(FileError::Provider(format!(
        "{} is a symbolic link, which this host cannot create",
        path.as_str()
    )))
}

/// One entry captured for an archive.
pub(crate) enum ArchiveEntry {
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
pub(crate) struct ExtractedEntry {
    /// Path inside the server root, normalized.
    pub(crate) path: RootPath,
    /// What kind of entry it is.
    pub(crate) kind: ExtractedKind,
    /// Octal mode text.
    pub(crate) mode: String,
}

/// What an archive entry carries.
pub(crate) enum ExtractedKind {
    /// A directory.
    Directory,
    /// A regular file.
    File {
        /// The file bytes.
        content: Vec<u8>,
    },
    /// A symbolic link.
    Symlink {
        /// The link target.
        target: String,
    },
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
pub(crate) fn build_archive(entries: &[ArchiveEntry], gzip: bool) -> Result<Vec<u8>, FileError> {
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
pub(crate) fn read_archive(bytes: &[u8]) -> Result<Vec<ExtractedEntry>, FileError> {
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

/// Whether a symbolic link target stays inside the server root.
fn safe_link_target(target: &str) -> bool {
    !target.is_empty() && !target.starts_with('/') && !target.split('/').any(|part| part == "..")
}

#[async_trait]
impl FileProvider for WingsProvider {
    fn supports_files(&self) -> bool {
        true
    }

    async fn list_files(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        let root = resolve_root(self, id)?;
        let directory = resolve_existing(&root, path)?;
        let meta = fs::metadata(&directory).map_err(|error| io_error(path, &error))?;
        if !meta.is_dir() {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(&directory).map_err(|error| io_error(path, &error))? {
            let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Ok(child) = path.join(name) else {
                continue;
            };
            let meta =
                fs::symlink_metadata(entry.path()).map_err(|error| io_error(&child, &error))?;
            entries.push(metadata_entry(&child, &meta));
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
        let root = resolve_root(self, id)?;
        let directory = resolve_existing(&root, path)?;
        let meta = fs::metadata(&directory).map_err(|error| io_error(path, &error))?;
        if !meta.is_dir() {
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
        let root = resolve_root(self, id)?;
        let target = resolve_existing(&root, path)?;
        let meta = fs::metadata(&target).map_err(|error| io_error(path, &error))?;
        if !meta.is_file() {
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
        if meta.len() > limit {
            return Err(FileError::TooLarge(format!(
                "{} is {} bytes, above the {limit} byte limit",
                path.as_str(),
                meta.len()
            )));
        }
        let content = fs::read(&target).map_err(|error| io_error(path, &error))?;
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(FileError::TooLarge(format!(
                "{} is {size} bytes, above the {limit} byte limit",
                path.as_str()
            )));
        }
        let entry_meta = fs::symlink_metadata(&target).map_err(|error| io_error(path, &error))?;
        Ok(FileContent {
            content,
            entry: metadata_entry(path, &entry_meta),
        })
    }

    async fn write_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
    ) -> Result<FileEntry, FileError> {
        self.write_entry(id, path, content, "644")
    }

    async fn create_directory(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::AlreadyExists("/".to_owned()));
        }
        let root = resolve_root(self, id)?;
        let target = resolve_write(&root, path)?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err(FileError::AlreadyExists(path.as_str().to_owned()));
        }
        fs::create_dir(&target).map_err(|error| io_error(path, &error))?;
        set_mode(&target, "755").map_err(|error| io_error(path, &error))?;
        let meta = fs::symlink_metadata(&target).map_err(|error| io_error(path, &error))?;
        Ok(metadata_entry(path, &meta))
    }

    async fn rename_file(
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
        let root = resolve_root(self, id)?;
        let source_path = resolve_existing(&root, source)?;
        let destination_path = resolve_write(&root, destination)?;
        if fs::symlink_metadata(&destination_path).is_ok() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        fs::rename(&source_path, &destination_path).map_err(|error| io_error(source, &error))?;
        let meta = fs::symlink_metadata(&destination_path)
            .map_err(|error| io_error(destination, &error))?;
        Ok(metadata_entry(destination, &meta))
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
        let root = resolve_root(self, id)?;
        let source_path = resolve_existing(&root, source)?;
        let destination_path = resolve_write(&root, destination)?;
        if fs::symlink_metadata(&destination_path).is_ok() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        copy_tree(&source_path, &destination_path, source)?;
        let meta = fs::symlink_metadata(&destination_path)
            .map_err(|error| io_error(destination, &error))?;
        Ok(metadata_entry(destination, &meta))
    }

    async fn delete_files(
        &self,
        id: &ExternalId,
        paths: &[RootPath],
    ) -> Result<Vec<String>, FileError> {
        let root = resolve_root(self, id)?;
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
                let directory = resolve_existing(&root, &parent)?;
                let meta = fs::metadata(&directory).map_err(|error| io_error(&parent, &error))?;
                if !meta.is_dir() {
                    return Err(FileError::NotFound(parent.as_str().to_owned()));
                }
                let pattern = path.name().unwrap_or("");
                for entry in fs::read_dir(&directory).map_err(|error| io_error(&parent, &error))? {
                    let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else {
                        continue;
                    };
                    if glob_match(pattern, name) {
                        targets.push(parent.join(name)?);
                    }
                }
            } else {
                resolve_existing(&root, path)?;
                targets.push(path.clone());
            }
        }
        let mut deleted = Vec::new();
        for target in targets {
            if deleted.contains(&target.as_str().to_owned()) {
                continue;
            }
            let path = resolve_parent(&root, &target)?;
            remove_entry(&path, &target)?;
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
        let root = resolve_root(self, id)?;
        let target = resolve_existing(&root, path)?;
        set_mode(&target, permissions).map_err(|error| io_error(path, &error))?;
        let meta = fs::symlink_metadata(&target).map_err(|error| io_error(path, &error))?;
        Ok(metadata_entry(path, &meta))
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
        let root = resolve_root(self, id)?;
        let destination_path = resolve_write(&root, destination)?;
        if fs::symlink_metadata(&destination_path).is_ok() {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        let gzip = gzip_requested(format, destination)?;
        let mut entries = Vec::new();
        for source in sources {
            let Some(name) = source.name() else {
                return Err(FileError::InvalidPath(source.as_str().to_owned()));
            };
            let source_path = resolve_existing(&root, source)?;
            collect_archive(&source_path, name.to_owned(), source, &mut entries)?;
        }
        if entries.is_empty() {
            return Err(FileError::Provider("no files to compress".to_owned()));
        }
        let archive = build_archive(&entries, gzip)?;
        fs::write(&destination_path, archive).map_err(|error| io_error(destination, &error))?;
        set_mode(&destination_path, "644").map_err(|error| io_error(destination, &error))?;
        let meta = fs::symlink_metadata(&destination_path)
            .map_err(|error| io_error(destination, &error))?;
        Ok(metadata_entry(destination, &meta))
    }

    async fn decompress_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        let root = resolve_root(self, id)?;
        let source_path = resolve_existing(&root, source)?;
        let source_meta =
            fs::symlink_metadata(&source_path).map_err(|error| io_error(source, &error))?;
        if !source_meta.is_file() {
            return Err(FileError::NotFound(source.as_str().to_owned()));
        }
        let destination_path = resolve_existing(&root, destination)?;
        let destination_meta =
            fs::metadata(&destination_path).map_err(|error| io_error(destination, &error))?;
        if !destination_meta.is_dir() {
            return Err(FileError::NotFound(destination.as_str().to_owned()));
        }
        let bytes = fs::read(&source_path).map_err(|error| io_error(source, &error))?;
        let mut created = Vec::new();
        for entry in read_archive(&bytes)? {
            let target = join_from(destination, &entry.path)?;
            match entry.kind {
                ExtractedKind::Directory => {
                    let existed = fs::symlink_metadata(root.join(relative(&target))).is_ok();
                    ensure_directory(&root, &target)?;
                    if !existed {
                        let path = resolve_existing(&root, &target)?;
                        let meta = fs::symlink_metadata(&path)
                            .map_err(|error| io_error(&target, &error))?;
                        created.push(metadata_entry(&target, &meta));
                    }
                }
                ExtractedKind::File { content } => {
                    let parent = target
                        .parent()
                        .ok_or_else(|| FileError::InvalidPath(target.as_str().to_owned()))?;
                    ensure_directory(&root, &parent)?;
                    let path = resolve_write(&root, &target)?;
                    if fs::symlink_metadata(&path).is_ok() {
                        return Err(FileError::AlreadyExists(target.as_str().to_owned()));
                    }
                    fs::write(&path, content).map_err(|error| io_error(&target, &error))?;
                    set_mode(&path, &entry.mode).map_err(|error| io_error(&target, &error))?;
                    let meta =
                        fs::symlink_metadata(&path).map_err(|error| io_error(&target, &error))?;
                    created.push(metadata_entry(&target, &meta));
                }
                ExtractedKind::Symlink { target: link } => {
                    if !safe_link_target(&link) {
                        return Err(FileError::InvalidPath(format!(
                            "{} points outside the server root",
                            target.as_str()
                        )));
                    }
                    let parent = target
                        .parent()
                        .ok_or_else(|| FileError::InvalidPath(target.as_str().to_owned()))?;
                    ensure_directory(&root, &parent)?;
                    let path = resolve_write(&root, &target)?;
                    if fs::symlink_metadata(&path).is_ok() {
                        return Err(FileError::AlreadyExists(target.as_str().to_owned()));
                    }
                    create_symlink(&link, &path, &target)?;
                    let meta =
                        fs::symlink_metadata(&path).map_err(|error| io_error(&target, &error))?;
                    created.push(metadata_entry(&target, &meta));
                }
            }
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
        let root = resolve_root(self, id)?;
        let directory_path = resolve_existing(&root, directory)?;
        let meta = fs::metadata(&directory_path).map_err(|error| io_error(directory, &error))?;
        if !meta.is_dir() {
            return Err(FileError::NotFound(directory.as_str().to_owned()));
        }
        let target = directory.join(filename)?;
        let target_path = resolve_write(&root, &target)?;
        if fs::symlink_metadata(&target_path).is_ok() {
            return Err(FileError::AlreadyExists(target.as_str().to_owned()));
        }
        let content = self
            .fetcher()
            .fetch(url, header)
            .await
            .map_err(FileError::Provider)?;
        fs::write(&target_path, content).map_err(|error| io_error(&target, &error))?;
        set_mode(&target_path, "644").map_err(|error| io_error(&target, &error))?;
        let meta = fs::symlink_metadata(&target_path).map_err(|error| io_error(&target, &error))?;
        Ok(metadata_entry(&target, &meta))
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
        let root = resolve_root(self, id)?;
        let target = resolve_existing(&root, path)?;
        let meta = fs::metadata(&target).map_err(|error| io_error(path, &error))?;
        if !meta.is_file() {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        fs::read(&target).map_err(|error| io_error(path, &error))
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
        self.write_entry(id, path, content, "644")
    }
}

/// Capture every entry under `root` as archive entries under `prefix`.
pub(crate) fn archive_tree(
    root: &Path,
    prefix: &str,
    entries: &mut Vec<ArchiveEntry>,
) -> Result<(), FileError> {
    if !root.exists() {
        return Err(FileError::NotFound("/".to_owned()));
    }
    let root_path = RootPath::parse("/")?;
    for entry in fs::read_dir(root).map_err(|error| io_error(&root_path, &error))? {
        let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let path = RootPath::parse(&format!("/{name}"))?;
        collect_archive(&entry.path(), format!("{prefix}/{name}"), &path, entries)?;
    }
    Ok(())
}

/// Extract archive entries into `root`, optionally clearing it first.
pub(crate) fn extract_entries(
    root: &Path,
    entries: &[ExtractedEntry],
    truncate: bool,
) -> Result<(), FileError> {
    fs::create_dir_all(root).map_err(|error| FileError::Provider(error.to_string()))?;
    let root = fs::canonicalize(root).map_err(|error| FileError::Provider(error.to_string()))?;
    if truncate {
        for entry in fs::read_dir(&root).map_err(|error| FileError::Provider(error.to_string()))? {
            let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
            remove_entry(&entry.path(), &RootPath::parse("/")?)?;
        }
    }
    for entry in entries {
        let target = &entry.path;
        if target.is_root() {
            continue;
        }
        match &entry.kind {
            ExtractedKind::Directory => ensure_directory(&root, target)?,
            ExtractedKind::File { content } => {
                let parent = target
                    .parent()
                    .ok_or_else(|| FileError::InvalidPath(target.as_str().to_owned()))?;
                ensure_directory(&root, &parent)?;
                let path = resolve_write(&root, target)?;
                fs::write(&path, content).map_err(|error| io_error(target, &error))?;
                set_mode(&path, &entry.mode).map_err(|error| io_error(target, &error))?;
            }
            ExtractedKind::Symlink { target: link } => {
                if !safe_link_target(link) {
                    return Err(FileError::InvalidPath(format!(
                        "{} points outside the server root",
                        target.as_str()
                    )));
                }
                let parent = target
                    .parent()
                    .ok_or_else(|| FileError::InvalidPath(target.as_str().to_owned()))?;
                ensure_directory(&root, &parent)?;
                let path = resolve_write(&root, target)?;
                create_symlink(link, &path, target)?;
            }
        }
    }
    Ok(())
}

/// Capture one filesystem entry and its contents for an archive.
fn collect_archive(
    source: &Path,
    archive_path: String,
    path: &RootPath,
    entries: &mut Vec<ArchiveEntry>,
) -> Result<(), FileError> {
    let meta = fs::symlink_metadata(source).map_err(|error| io_error(path, &error))?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(source).map_err(|error| io_error(path, &error))?;
        entries.push(ArchiveEntry::Symlink {
            path: archive_path,
            target: target.to_string_lossy().into_owned(),
            modified_at_unix_ms: modified_ms(&meta),
        });
        return Ok(());
    }
    if meta.is_dir() {
        entries.push(ArchiveEntry::Directory {
            path: archive_path.clone(),
            mode: permissions_of(&meta),
            modified_at_unix_ms: modified_ms(&meta),
        });
        for entry in fs::read_dir(source).map_err(|error| io_error(path, &error))? {
            let entry = entry.map_err(|error| FileError::Provider(error.to_string()))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Ok(child) = path.join(name) else {
                continue;
            };
            collect_archive(
                &entry.path(),
                format!("{archive_path}/{name}"),
                &child,
                entries,
            )?;
        }
        return Ok(());
    }
    let content = fs::read(source).map_err(|error| io_error(path, &error))?;
    entries.push(ArchiveEntry::File {
        path: archive_path,
        mode: permissions_of(&meta),
        modified_at_unix_ms: modified_ms(&meta),
        content,
    });
    Ok(())
}

impl WingsProvider {
    /// Create or overwrite a file, preserving an existing file's mode.
    fn write_entry(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
        default_mode: &str,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::InvalidPath(path.as_str().to_owned()));
        }
        let root = resolve_root(self, id)?;
        let target = resolve_write(&root, path)?;
        match fs::symlink_metadata(&target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(FileError::NotEditable(path.as_str().to_owned()));
            }
            Ok(meta) if meta.is_dir() => {
                return Err(FileError::AlreadyExists(path.as_str().to_owned()));
            }
            Ok(_) => {
                fs::write(&target, content).map_err(|error| io_error(path, &error))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::write(&target, content).map_err(|error| io_error(path, &error))?;
                set_mode(&target, default_mode).map_err(|error| io_error(path, &error))?;
            }
            Err(error) => return Err(io_error(path, &error)),
        }
        let meta = fs::symlink_metadata(&target).map_err(|error| io_error(path, &error))?;
        Ok(metadata_entry(path, &meta))
    }
}
