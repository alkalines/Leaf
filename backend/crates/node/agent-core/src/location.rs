//! Storage locations: the named storage targets on a node, their allowed
//! parents, and their capacity and usage readings.

use std::path::{Component, Path, PathBuf};

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// Whether a storage location is a directory or a block device-level source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    /// A directory inside an allowed parent.
    Directory,
    /// A ZFS dataset, LVM volume group, or Ceph pool.
    Block,
}

/// What a storage location is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationPurpose {
    /// Instance root disks.
    InstanceDisks,
    /// Game server data directories.
    GameData,
    /// Backup archives.
    Backups,
    /// Transfer archives.
    Archives,
}

/// A named storage target on a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageLocation {
    /// The location name.
    pub name: String,
    /// Whether it is a directory or a block source.
    pub kind: LocationKind,
    /// The host directory path for a directory location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The device-level source for a block location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: LocationPurpose,
    /// The Incus pool driver for an instance location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_driver: Option<String>,
}

/// A directory location that exists and has been measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryLocation {
    /// The canonical directory path.
    pub path: PathBuf,
    /// Total capacity in bytes, when the host can measure it.
    pub total_bytes: Option<u64>,
    /// Used bytes under the directory.
    pub used_bytes: Option<u64>,
    /// Free capacity in bytes, when the host can measure it.
    pub free_bytes: Option<u64>,
}

/// A location prepared for use: a created directory or a block source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreparedLocation {
    /// A directory location that was created inside an allowed parent.
    Directory {
        /// The canonical directory path.
        path: PathBuf,
        /// Total capacity in bytes, when measurable.
        total_bytes: Option<u64>,
        /// Used bytes under the directory.
        used_bytes: Option<u64>,
        /// Free capacity in bytes, when measurable.
        free_bytes: Option<u64>,
    },
    /// A block location: a ZFS dataset, LVM volume group, or Ceph pool.
    Block {
        /// The device-level source.
        source: String,
        /// The Incus pool driver, when one was named.
        pool_driver: Option<String>,
    },
}

/// The container path a host absolute parent resolves to: `/host/<parent>`.
///
/// The node container mounts the host root once at `/host`; the agent creates
/// a symlink at the host absolute path pointing here so host paths work
/// verbatim inside the container.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when `parent` is not an absolute path
/// or contains a traversal component.
pub fn container_parent_path(parent: &str) -> Result<PathBuf, DomainError> {
    let path = normalize_absolute(parent, "allowed_parent")?;
    let relative = path.strip_prefix("/").unwrap_or(&path);
    Ok(Path::new("/host").join(relative))
}

/// Make `parent` resolve to `/host/<parent>` inside the container rooted at
/// `container_root`.
///
/// The production agent passes `/` as `container_root`; tests pass a temporary
/// directory so the symlink lands there instead of on the test host's root.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for a non-absolute parent and
/// [`DomainError::Conflict`] when something other than the expected symlink
/// already occupies the link path, or the symlink cannot be created.
pub fn ensure_parent_symlink(parent: &str, container_root: &Path) -> Result<PathBuf, DomainError> {
    let normalized = normalize_absolute(parent, "allowed_parent")?;
    let relative = normalized.strip_prefix("/").unwrap_or(&normalized);
    let link = container_root.join(relative);
    let target = container_parent_path(parent)?;

    if let Ok(existing) = std::fs::symlink_metadata(&link) {
        if existing.file_type().is_symlink()
            && std::fs::read_link(&link).ok().as_deref() == Some(target.as_path())
        {
            return Ok(link);
        }
        return Err(DomainError::conflict(format!(
            "`{}` already exists and is not the parent symlink to `{}`",
            link.display(),
            target.display()
        )));
    }

    if let Some(parent_directory) = link.parent()
        && !parent_directory.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent_directory).map_err(|error| {
            DomainError::unavailable(format!(
                "cannot create the parent directory for `{}`: {error}",
                link.display()
            ))
        })?;
    }
    std::os::unix::fs::symlink(&target, &link).map_err(|error| {
        DomainError::unavailable(format!(
            "cannot link `{}` to `{}`: {error}",
            link.display(),
            target.display()
        ))
    })?;
    Ok(link)
}

/// Validate a directory location path against the node's allowed parents,
/// resolving symlinks and returning the canonical path.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the path is not absolute, contains
/// a traversal component, lies outside every allowed parent, or an allowed
/// parent is missing or not absolute.
pub fn resolve_directory_location(
    path: &str,
    allowed_parents: &[String],
) -> Result<PathBuf, DomainError> {
    let candidate = normalize_absolute(path, "path")?;
    if allowed_parents.is_empty() {
        return Err(DomainError::validation(
            "path",
            "no allowed storage parents are declared",
        ));
    }

    let mut parents = Vec::with_capacity(allowed_parents.len());
    for parent in allowed_parents {
        let parent_path = normalize_absolute(parent, "allowed_parent")?;
        let canonical = std::fs::canonicalize(&parent_path).map_err(|error| {
            DomainError::validation(
                "allowed_parent",
                format!("parent `{parent}` is missing or unreadable: {error}"),
            )
        })?;
        parents.push(canonical);
    }

    let resolved = resolve_existing_ancestor(&candidate)?;
    if !parents.iter().any(|parent| resolved.starts_with(parent)) {
        return Err(DomainError::validation(
            "path",
            format!(
                "`{}` is outside every allowed storage parent",
                candidate.display()
            ),
        ));
    }
    Ok(resolved)
}

/// Measure an existing directory location inside an allowed parent without
/// creating it.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the location escapes every allowed
/// parent or a parent is missing, and [`DomainError::Unavailable`] when the
/// directory does not exist or cannot be measured.
pub fn measure_directory_location(
    path: &str,
    allowed_parents: &[String],
) -> Result<DirectoryLocation, DomainError> {
    let resolved = resolve_directory_location(path, allowed_parents)?;
    let canonical = std::fs::canonicalize(&resolved).map_err(|error| {
        DomainError::unavailable(format!(
            "cannot canonicalize the location `{}`: {error}",
            resolved.display()
        ))
    })?;
    let used_bytes = directory_size(&canonical);
    let (total_bytes, free_bytes) = disk_capacity(&canonical);
    Ok(DirectoryLocation {
        path: canonical,
        total_bytes,
        used_bytes: Some(used_bytes),
        free_bytes,
    })
}

/// Validate, create and measure a directory location inside an allowed parent.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the location escapes every allowed
/// parent or a parent is missing, and [`DomainError::Unavailable`] when the
/// directory cannot be created or measured.
pub fn create_directory_location(
    path: &str,
    allowed_parents: &[String],
) -> Result<DirectoryLocation, DomainError> {
    let resolved = resolve_directory_location(path, allowed_parents)?;
    std::fs::create_dir_all(&resolved).map_err(|error| {
        DomainError::unavailable(format!(
            "cannot create the location `{}`: {error}",
            resolved.display()
        ))
    })?;
    measure_directory_location(path, allowed_parents)
}

/// Prepare a storage location: create and measure a directory inside an
/// allowed parent, or accept a block source without the parent rule.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a directory location escapes every
/// allowed parent, a parent is missing, or a location is missing its path or
/// source.
pub fn prepare_location(
    location: &StorageLocation,
    allowed_parents: &[String],
) -> Result<PreparedLocation, DomainError> {
    match location.kind {
        LocationKind::Directory => {
            let path = location.path.as_deref().ok_or_else(|| {
                DomainError::validation("path", "a directory location requires a path")
            })?;
            let directory = create_directory_location(path, allowed_parents)?;
            Ok(PreparedLocation::Directory {
                path: directory.path,
                total_bytes: directory.total_bytes,
                used_bytes: directory.used_bytes,
                free_bytes: directory.free_bytes,
            })
        }
        LocationKind::Block => {
            let source = location
                .source
                .as_deref()
                .map(str::trim)
                .filter(|source| !source.is_empty())
                .ok_or_else(|| {
                    DomainError::validation("source", "a block location requires a source")
                })?;
            Ok(PreparedLocation::Block {
                source: source.to_owned(),
                pool_driver: location.pool_driver.clone(),
            })
        }
    }
}

/// Require an absolute path with no traversal components.
fn normalize_absolute(text: &str, field: &'static str) -> Result<PathBuf, DomainError> {
    let path = Path::new(text);
    if !path.is_absolute() {
        return Err(DomainError::validation(
            field,
            format!("`{text}` is not an absolute path"),
        ));
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::RootDir => normalized.push("/"),
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(DomainError::validation(
                    field,
                    format!("`{text}` contains a traversal component"),
                ));
            }
            Component::Prefix(_) => {
                return Err(DomainError::validation(
                    field,
                    format!("`{text}` is not a Unix absolute path"),
                ));
            }
        }
    }
    Ok(normalized)
}

/// Resolve a path that may not exist yet by canonicalizing its deepest
/// existing ancestor and appending the remaining components.
fn resolve_existing_ancestor(path: &Path) -> Result<PathBuf, DomainError> {
    let mut existing = path.to_path_buf();
    let mut remainder: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(mut canonical) = std::fs::canonicalize(&existing) {
            for part in remainder.into_iter().rev() {
                canonical.push(part);
            }
            return Ok(canonical);
        }
        let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
            return Err(DomainError::unavailable(format!(
                "cannot resolve `{}`",
                path.display()
            )));
        };
        remainder.push(name);
        if !existing.pop() {
            return Err(DomainError::unavailable(format!(
                "cannot resolve `{}`",
                path.display()
            )));
        }
    }
}

/// Sum the regular file sizes under `path`, never following symlinks.
fn directory_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0_u64;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            total = total.saturating_add(directory_size(&entry.path()));
        } else if metadata.is_file() {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

/// The total and available bytes of the filesystem holding `path`.
fn disk_capacity(path: &Path) -> (Option<u64>, Option<u64>) {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return (None, None);
    };
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let Some(disk) = disks
        .iter()
        .filter(|disk| canonical.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
    else {
        return (None, None);
    };
    (Some(disk.total_space()), Some(disk.available_space()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_directory(label: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let directory =
            std::env::temp_dir().join(format!("leaf-location-{label}-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("the test directory");
        directory
    }

    fn directory_location(path: &str) -> StorageLocation {
        StorageLocation {
            name: "data".to_owned(),
            kind: LocationKind::Directory,
            path: Some(path.to_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
        }
    }

    #[test]
    fn a_directory_location_inside_a_parent_is_created_and_measured() {
        let root = temp_directory("valid");
        let parent = root.join("parent");
        std::fs::create_dir_all(&parent).expect("the parent");
        let location = parent.join("servers");
        let parents = vec![parent.to_string_lossy().into_owned()];

        let created = create_directory_location(&location.to_string_lossy(), &parents)
            .expect("a valid location");

        assert!(location.is_dir());
        assert_eq!(
            created.path,
            std::fs::canonicalize(&location).expect("canonical")
        );
        assert!(created.total_bytes.is_some_and(|total| total > 0));
        assert_eq!(created.used_bytes, Some(0));

        std::fs::write(location.join("level.dat"), vec![0_u8; 128]).expect("the file");
        let again = create_directory_location(&location.to_string_lossy(), &parents)
            .expect("the existing location");
        assert_eq!(again.used_bytes, Some(128));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn measuring_a_directory_location_reports_usage_without_creating_it() {
        let root = temp_directory("measure");
        let parent = root.join("parent");
        std::fs::create_dir_all(&parent).expect("the parent");
        let parents = vec![parent.to_string_lossy().into_owned()];
        let location = parent.join("servers");

        let error = measure_directory_location(&location.to_string_lossy(), &parents)
            .expect_err("a missing location cannot be measured");
        assert!(
            matches!(error, leaf_kernel::error::DomainError::Unavailable { .. }),
            "{error}"
        );
        assert!(!location.exists(), "measuring never creates the location");

        std::fs::create_dir_all(&location).expect("the location");
        std::fs::write(location.join("level.dat"), vec![0_u8; 64]).expect("the file");
        let measured =
            measure_directory_location(&location.to_string_lossy(), &parents).expect("measured");
        assert_eq!(
            measured.path,
            std::fs::canonicalize(&location).expect("canonical")
        );
        assert_eq!(measured.used_bytes, Some(64));
        assert!(measured.total_bytes.is_some_and(|total| total > 0));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_block_location_is_accepted_without_a_parent() {
        let location = StorageLocation {
            name: "fast".to_owned(),
            kind: LocationKind::Block,
            path: None,
            source: Some("tank/leaf".to_owned()),
            purpose: LocationPurpose::InstanceDisks,
            pool_driver: Some("zfs".to_owned()),
        };

        let prepared = prepare_location(&location, &[]).expect("a block location");

        assert_eq!(
            prepared,
            PreparedLocation::Block {
                source: "tank/leaf".to_owned(),
                pool_driver: Some("zfs".to_owned()),
            }
        );
    }

    #[test]
    fn a_directory_location_outside_every_parent_is_refused() {
        let root = temp_directory("escape");
        let parent = root.join("parent");
        let outside = root.join("outside");
        std::fs::create_dir_all(&parent).expect("the parent");
        std::fs::create_dir_all(&outside).expect("the outside directory");
        let parents = vec![parent.to_string_lossy().into_owned()];

        let error = create_directory_location(&outside.join("servers").to_string_lossy(), &parents)
            .expect_err("an escaping location");

        assert!(matches!(
            error,
            leaf_kernel::error::DomainError::Validation { .. }
        ));
        assert!(error.to_string().contains("parent"), "{error}");
        assert!(!outside.join("servers").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_symlink_escaping_a_parent_is_refused() {
        let root = temp_directory("symlink");
        let parent = root.join("parent");
        let outside = root.join("outside");
        std::fs::create_dir_all(&parent).expect("the parent");
        std::fs::create_dir_all(&outside).expect("the outside directory");
        std::os::unix::fs::symlink(&outside, parent.join("escape")).expect("the symlink");
        let parents = vec![parent.to_string_lossy().into_owned()];

        let error =
            create_directory_location(&parent.join("escape/servers").to_string_lossy(), &parents)
                .expect_err("a symlink escaping the parent");

        assert!(matches!(
            error,
            leaf_kernel::error::DomainError::Validation { .. }
        ));
        assert!(!outside.join("servers").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_parent_is_refused() {
        let root = temp_directory("missing");
        let missing = root.join("missing");
        let parents = vec![missing.to_string_lossy().into_owned()];

        let error = create_directory_location(&missing.join("servers").to_string_lossy(), &parents)
            .expect_err("a missing parent");

        assert!(matches!(
            error,
            leaf_kernel::error::DomainError::Validation { .. }
        ));
        assert!(error.to_string().contains("missing"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_allowed_parent_gets_a_container_symlink_to_the_host_root() {
        let container = temp_directory("container");
        let link = ensure_parent_symlink("/data", &container).expect("the parent symlink");

        assert_eq!(link, container.join("data"));
        assert_eq!(
            std::fs::read_link(&link).expect("a symlink"),
            PathBuf::from("/host/data")
        );
        assert_eq!(
            container_parent_path("/data").expect("the container path"),
            PathBuf::from("/host/data")
        );
        assert_eq!(
            ensure_parent_symlink("/data", &container).expect("idempotent"),
            link
        );
        assert!(ensure_parent_symlink("relative", &container).is_err());
        let _ = std::fs::remove_dir_all(&container);
    }

    #[test]
    fn a_directory_location_prepares_through_the_location_rule() {
        let root = temp_directory("prepare");
        let parent = root.join("parent");
        std::fs::create_dir_all(&parent).expect("the parent");
        let path = parent.join("servers");
        let location = directory_location(&path.to_string_lossy());

        let prepared = prepare_location(&location, &[parent.to_string_lossy().into_owned()])
            .expect("prepared");

        match prepared {
            PreparedLocation::Directory {
                path: prepared_path,
                ..
            } => {
                assert_eq!(
                    prepared_path,
                    std::fs::canonicalize(&path).expect("canonical")
                );
            }
            PreparedLocation::Block { .. } => panic!("expected a directory location"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
