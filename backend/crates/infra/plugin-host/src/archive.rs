//! Extension archive validation and safe extraction.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;

use domain_extensions::LanguagePack;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::error::ExtensionError;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, validate_relative_path};

/// Maximum size of the manifest read from an archive before validation.
const MAX_MANIFEST_BYTES: u64 = 128 * 1024;

/// Validated archive contents held in memory before extraction.
pub(crate) struct ParsedArchive {
    /// Parsed and validated manifest.
    pub manifest: Manifest,
    /// Files keyed by path relative to the extension root.
    pub files: Vec<(String, Vec<u8>)>,
}

/// SHA-256 digest of `bytes` as lowercase hexadecimal.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Validate and read an extension archive without writing to disk.
///
/// The whole archive is checked against the traversal, size, entry-count,
/// compression-ratio, checksum, and manifest rules before any file is
/// extracted, so a rejected archive writes nothing.
///
/// # Errors
///
/// Returns [`ExtensionError::ChecksumMismatch`],
/// [`ExtensionError::Traversal`], [`ExtensionError::Archive`], or
/// [`ExtensionError::Validation`] when a rule fails.
pub(crate) fn read_archive(
    bytes: &[u8],
    checksum: Option<&str>,
    limits: &HostLimits,
) -> Result<ParsedArchive, ExtensionError> {
    if bytes.len() as u64 > limits.max_archive_bytes {
        return Err(ExtensionError::Archive(format!(
            "archive is {} bytes, above the {} byte limit",
            bytes.len(),
            limits.max_archive_bytes
        )));
    }
    verify_checksum(bytes, checksum)?;

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| ExtensionError::Archive(format!("cannot open archive: {error}")))?;
    if archive.len() > limits.max_archive_entries {
        return Err(ExtensionError::Archive(format!(
            "archive has {} entries, above the {} entry limit",
            archive.len(),
            limits.max_archive_entries
        )));
    }
    let entries = read_entries(&mut archive, limits)?;
    if entries.is_empty() {
        return Err(ExtensionError::Archive("archive has no files".into()));
    }
    let prefix = layout_prefix(&entries)?;
    let manifest = read_manifest(&mut archive, &entries, &prefix)?;
    verify_entrypoint(&entries, &prefix, &manifest)?;
    let files = collect_files(&mut archive, &entries, &prefix, limits)?;
    verify_language_packs(&files, &manifest)?;
    Ok(ParsedArchive { manifest, files })
}

fn verify_language_packs(
    files: &[(String, Vec<u8>)],
    manifest: &Manifest,
) -> Result<(), ExtensionError> {
    for decl in &manifest.extension_points.language_packs {
        let Some((_, bytes)) = files.iter().find(|(path, _)| path == &decl.path) else {
            return Err(ExtensionError::Archive(format!(
                "archive has no language pack `{}`",
                decl.path
            )));
        };
        let keys: BTreeMap<String, String> = serde_json::from_slice(bytes).map_err(|error| {
            ExtensionError::Validation(format!("language pack `{}`: {error}", decl.path))
        })?;
        LanguagePack {
            locale: decl.locale.clone(),
            keys,
        }
        .validate()
        .map_err(|error| {
            ExtensionError::Validation(format!("language pack `{}`: {error}", decl.path))
        })?;
    }
    Ok(())
}

fn read_entries<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    limits: &HostLimits,
) -> Result<Vec<Entry>, ExtensionError> {
    let mut entries = Vec::new();
    let mut declared_total: u64 = 0;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|error| ExtensionError::Archive(format!("entry {index}: {error}")))?;
        let raw_name = file
            .name()
            .map_err(|error| ExtensionError::Archive(format!("entry {index}: {error}")))?
            .into_owned();
        let is_dir = file.is_dir();
        let normalized = raw_name.strip_suffix('/').unwrap_or(&raw_name).to_owned();
        validate_relative_path(&normalized)
            .map_err(|reason| ExtensionError::Traversal(format!("`{raw_name}`: {reason}")))?;
        if file.is_symlink() {
            return Err(ExtensionError::Traversal(format!(
                "`{raw_name}` is a symbolic link"
            )));
        }
        if is_dir {
            continue;
        }
        let size = file.size();
        verify_entry_size(&raw_name, size, file.compressed_size(), limits)?;
        declared_total = declared_total
            .checked_add(size)
            .ok_or_else(|| ExtensionError::Archive("archive size overflow".into()))?;
        if declared_total > limits.max_extracted_bytes {
            return Err(ExtensionError::Archive(format!(
                "archive expands beyond the {} byte limit",
                limits.max_extracted_bytes
            )));
        }
        entries.push(Entry {
            index,
            name: normalized,
            size,
        });
    }
    Ok(entries)
}

fn verify_entry_size(
    name: &str,
    size: u64,
    compressed: u64,
    limits: &HostLimits,
) -> Result<(), ExtensionError> {
    if size == 0 {
        return Ok(());
    }
    let ratio_ok = if compressed == 0 {
        size <= 1024
    } else {
        size <= compressed.saturating_mul(limits.max_compression_ratio)
    };
    if ratio_ok {
        Ok(())
    } else {
        Err(ExtensionError::Archive(format!(
            "`{name}` exceeds the compression ratio limit"
        )))
    }
}

fn read_manifest<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    entries: &[Entry],
    prefix: &str,
) -> Result<Manifest, ExtensionError> {
    let manifest_name = format!("{prefix}manifest.json");
    let manifest_entry = entries
        .iter()
        .find(|entry| entry.name == manifest_name)
        .ok_or_else(|| ExtensionError::Archive("archive has no manifest.json".into()))?;
    let manifest_bytes = read_entry(archive, manifest_entry.index, MAX_MANIFEST_BYTES)?;
    let manifest = Manifest::from_json(&manifest_bytes)?;
    if !prefix.is_empty() {
        let directory = prefix.trim_end_matches('/');
        if manifest.id.as_str() != directory {
            return Err(ExtensionError::Validation(format!(
                "manifest identifier `{}` does not match archive directory `{directory}`",
                manifest.id
            )));
        }
    }
    Ok(manifest)
}

fn verify_entrypoint(
    entries: &[Entry],
    prefix: &str,
    manifest: &Manifest,
) -> Result<(), ExtensionError> {
    let entrypoint_name = format!("{prefix}{}", manifest.entrypoint);
    let entrypoint = entries
        .iter()
        .find(|entry| entry.name == entrypoint_name)
        .ok_or_else(|| {
            ExtensionError::Archive(format!(
                "archive has no entrypoint `{}`",
                manifest.entrypoint
            ))
        })?;
    if entrypoint.size == 0 {
        return Err(ExtensionError::Archive(
            "extension entrypoint is empty".into(),
        ));
    }
    Ok(())
}

fn collect_files<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    entries: &[Entry],
    prefix: &str,
    limits: &HostLimits,
) -> Result<Vec<(String, Vec<u8>)>, ExtensionError> {
    let mut files = Vec::with_capacity(entries.len());
    let mut seen = BTreeSet::new();
    let mut actual_total: u64 = 0;
    for entry in entries {
        let relative = entry
            .name
            .strip_prefix(prefix)
            .unwrap_or(&entry.name)
            .to_owned();
        if !seen.insert(relative.clone()) {
            return Err(ExtensionError::Archive(format!(
                "duplicate archive entry `{relative}`"
            )));
        }
        let data = read_entry(
            archive,
            entry.index,
            limits.max_extracted_bytes.saturating_add(1),
        )?;
        actual_total = actual_total
            .checked_add(data.len() as u64)
            .ok_or_else(|| ExtensionError::Archive("archive size overflow".into()))?;
        if actual_total > limits.max_extracted_bytes {
            return Err(ExtensionError::Archive(format!(
                "archive expands beyond the {} byte limit",
                limits.max_extracted_bytes
            )));
        }
        files.push((relative, data));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

struct Entry {
    index: usize,
    name: String,
    size: u64,
}

/// Detect whether archive files live at the root or under one top-level
/// directory, returning the prefix to strip.
fn layout_prefix(entries: &[Entry]) -> Result<String, ExtensionError> {
    if entries.iter().any(|entry| entry.name == "manifest.json") {
        return Ok(String::new());
    }
    let first = &entries[0].name;
    let Some((directory, _)) = first.split_once('/') else {
        return Err(ExtensionError::Archive(
            "archive has no manifest.json at its root".into(),
        ));
    };
    let prefix = format!("{directory}/");
    if !entries.iter().all(|entry| entry.name.starts_with(&prefix)) {
        return Err(ExtensionError::Archive(
            "archive files must share one top-level directory".into(),
        ));
    }
    Ok(prefix)
}

fn read_entry<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    index: usize,
    max_bytes: u64,
) -> Result<Vec<u8>, ExtensionError> {
    let file = archive
        .by_index(index)
        .map_err(|error| ExtensionError::Archive(format!("entry {index}: {error}")))?;
    let mut data = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|error| ExtensionError::Archive(format!("entry {index}: {error}")))?;
    if data.len() as u64 > max_bytes {
        return Err(ExtensionError::Archive(format!(
            "entry {index} exceeds the size limit"
        )));
    }
    Ok(data)
}

fn verify_checksum(bytes: &[u8], expected: Option<&str>) -> Result<(), ExtensionError> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let expected = expected.trim();
    let expected = expected.strip_prefix("sha256:").unwrap_or(expected);
    if sha256_hex(bytes) == expected.to_ascii_lowercase() {
        Ok(())
    } else {
        Err(ExtensionError::ChecksumMismatch)
    }
}

/// Write validated archive files under a fresh destination directory.
pub(crate) fn extract_files(
    files: &[(String, Vec<u8>)],
    destination: &Path,
) -> Result<(), ExtensionError> {
    for (relative, bytes) in files {
        validate_relative_path(relative).map_err(ExtensionError::Traversal)?;
        let target = destination.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                ExtensionError::Io(format!("create `{}`: {error}", parent.display()))
            })?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| {
                ExtensionError::Io(format!("create `{}`: {error}", target.display()))
            })?;
        file.write_all(bytes).map_err(|error| {
            ExtensionError::Io(format!("write `{}`: {error}", target.display()))
        })?;
    }
    Ok(())
}
