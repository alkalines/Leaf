//! Node-side data root health: availability, writability, and capacity.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::document::{DataRoot, DataRootPurpose};
use crate::error::FieldError;
use crate::handle::ConfigHandle;
use crate::secret::{contains_secret_value, redacted};

/// Counter that keeps probe file names unique within one process.
static PROBE_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Health of one configured data root as observed on the node.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRootHealth {
    name: String,
    path: PathBuf,
    purposes: Vec<DataRootPurpose>,
    available: bool,
    writable: bool,
    capacity_bytes: u64,
    free_bytes: u64,
    reason: Option<String>,
}

impl fmt::Debug for DataRootHealth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.to_string_lossy();
        formatter
            .debug_struct("DataRootHealth")
            .field("name", &redacted(&self.name))
            .field("path", &redacted(&path))
            .field("purposes", &self.purposes)
            .field("available", &self.available)
            .field("writable", &self.writable)
            .field("capacity_bytes", &self.capacity_bytes)
            .field("free_bytes", &self.free_bytes)
            .field("reason", &self.reason.as_deref().map(redacted))
            .finish()
    }
}

impl DataRootHealth {
    /// Builds a health report for `root` after validating its invariants.
    ///
    /// # Errors
    /// Returns field errors when free space exceeds capacity, a root is
    /// reported available while unwritable, or an unavailable root carries no
    /// reason.
    pub fn new(
        root: &DataRoot,
        available: bool,
        writable: bool,
        capacity_bytes: u64,
        free_bytes: u64,
        reason: Option<String>,
    ) -> Result<Self, Vec<FieldError>> {
        let mut errors = Vec::new();
        if free_bytes > capacity_bytes {
            errors.push(FieldError::invalid(
                "free_bytes",
                "free space exceeds capacity",
            ));
        }
        if available && !writable {
            errors.push(FieldError::invalid(
                "available",
                "an available root must be writable",
            ));
        }
        if !available && reason.as_deref().is_none_or(|text| text.trim().is_empty()) {
            errors.push(FieldError::invalid(
                "reason",
                "an unavailable root requires a reason",
            ));
        }
        if let Some(reason) = &reason
            && contains_secret_value(reason)
        {
            errors.push(FieldError::invalid(
                "reason",
                "must not contain a secret value",
            ));
        }
        if errors.is_empty() {
            Ok(Self::from_parts(
                root,
                available,
                writable,
                capacity_bytes,
                free_bytes,
                reason,
            ))
        } else {
            Err(errors)
        }
    }

    fn from_parts(
        root: &DataRoot,
        available: bool,
        writable: bool,
        capacity_bytes: u64,
        free_bytes: u64,
        reason: Option<String>,
    ) -> Self {
        Self {
            name: root.name().to_owned(),
            path: root.path().to_path_buf(),
            purposes: root.purposes().to_vec(),
            available,
            writable,
            capacity_bytes,
            free_bytes,
            reason,
        }
    }

    /// The configured root name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The configured root path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The purposes the root serves.
    #[must_use]
    pub fn purposes(&self) -> &[DataRootPurpose] {
        &self.purposes
    }

    /// Whether the root can accept new placement.
    #[must_use]
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether the filesystem accepted a write probe.
    #[must_use]
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Total filesystem capacity in bytes.
    #[must_use]
    pub fn capacity_bytes(&self) -> u64 {
        self.capacity_bytes
    }

    /// Free filesystem space in bytes.
    #[must_use]
    pub fn free_bytes(&self) -> u64 {
        self.free_bytes
    }

    /// Why the root is not available, when it is not.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// Reads the filesystem capacity holding a path.
pub trait RootCapacityProbe: Send + Sync {
    /// Returns total and free bytes of the filesystem containing `path`, or
    /// `None` when the filesystem cannot be identified.
    fn capacity(&self, path: &Path) -> Option<(u64, u64)>;
}

/// Filesystem capacity read through `sysinfo`.
#[derive(Debug, Default)]
struct SysinfoCapacity;

impl RootCapacityProbe for SysinfoCapacity {
    fn capacity(&self, path: &Path) -> Option<(u64, u64)> {
        let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
        let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        disks
            .iter()
            .filter(|disk| target.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len())
            .map(|disk| (disk.total_space(), disk.available_space()))
    }
}

/// Reports the health of one configured data root.
pub trait DataRootProbe: Send + Sync {
    /// Probes `root` and reports its health.
    fn probe(&self, root: &DataRoot) -> DataRootHealth;
}

/// Probes a root on the local filesystem: path presence, a write probe, and
/// filesystem capacity.
pub struct FilesystemDataRootProbe {
    capacity: Arc<dyn RootCapacityProbe>,
}

impl FilesystemDataRootProbe {
    /// Creates a probe backed by the host filesystem capacity.
    #[must_use]
    pub fn new() -> Self {
        Self {
            capacity: Arc::new(SysinfoCapacity),
        }
    }

    /// Creates a probe reading capacity from `capacity`.
    #[must_use]
    pub fn with_capacity(capacity: Arc<dyn RootCapacityProbe>) -> Self {
        Self { capacity }
    }
}

impl Default for FilesystemDataRootProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl DataRootProbe for FilesystemDataRootProbe {
    fn probe(&self, root: &DataRoot) -> DataRootHealth {
        let write_failure = check_writable(root.path()).err();
        let writable = write_failure.is_none();
        let measured = self.capacity.capacity(root.path());
        let (capacity_bytes, free_bytes) = measured.unwrap_or((0, 0));
        let reserve = root.reserve_bytes().unwrap_or(0);

        let reason = write_failure.or_else(|| match measured {
            None => Some("filesystem capacity is unavailable".to_owned()),
            Some(_) if free_bytes == 0 => Some("filesystem reports no free space".to_owned()),
            Some(_) if free_bytes <= reserve => Some(format!(
                "free space of {free_bytes} bytes is at or below the reserve of {reserve} bytes"
            )),
            Some(_) => None,
        });
        let available = reason.is_none();

        DataRootHealth::from_parts(
            root,
            available,
            writable,
            capacity_bytes,
            free_bytes,
            reason,
        )
    }
}

/// Probes every data root in the handle's current snapshot on the host
/// filesystem.
#[must_use]
pub fn probe_roots(handle: &ConfigHandle) -> Vec<DataRootHealth> {
    probe_roots_with(&FilesystemDataRootProbe::new(), handle)
}

/// Probes every data root in the handle's current snapshot with `probe`.
#[must_use]
pub fn probe_roots_with(probe: &dyn DataRootProbe, handle: &ConfigHandle) -> Vec<DataRootHealth> {
    let snapshot = handle.current();
    snapshot.desired().map_or_default(|desired| {
        desired
            .data_roots()
            .iter()
            .map(|root| probe.probe(root))
            .collect()
    })
}

/// Checks that `path` is an existing directory that accepts a probe file.
fn check_writable(path: &Path) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err("path is not a directory".to_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err("path is missing".to_owned());
        }
        Err(error) => return Err(format!("path is not accessible: {error}")),
    }

    let probe_file = path.join(format!(
        ".leaf-probe-{}-{}",
        std::process::id(),
        PROBE_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_file)
        .map_err(|error| format!("path is not writable: {error}"))?;
    drop(file);
    fs::remove_file(&probe_file).map_err(|error| format!("path is not writable: {error}"))
}
