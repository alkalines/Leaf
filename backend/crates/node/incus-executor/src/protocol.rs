//! The Incus executor's typed protocol.
//!
//! Requests are typed pool and instance operations. There is no field that
//! carries a raw Incus method, path, or body: unknown fields and unknown
//! operations fail deserialization, and every request is validated before the
//! daemon is contacted.

use provider_incus::{IncusKind, IncusStatus};
use serde::{Deserialize, Serialize};

use crate::service::ExecutorError;

/// Upper bound on a pool or instance name, in bytes.
pub const MAX_NAME_BYTES: usize = 64;
/// Upper bound on an image reference, in bytes.
pub const MAX_IMAGE_BYTES: usize = 256;
/// Upper bound on an instance's CPU cores.
pub const MAX_CORES: u32 = 256;
/// Upper bound on an instance's memory, in megabytes.
pub const MAX_MEMORY_MB: u64 = 1_048_576;
/// Upper bound on an instance's disk, in gigabytes.
pub const MAX_DISK_GB: u64 = 65_536;
/// The storage drivers the executor may create pools with.
pub const ALLOWED_POOL_DRIVERS: &[&str] = &["dir"];

/// One request to the Incus executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExecutorRequest {
    /// Create a storage pool backed by a confined data-root path.
    CreatePool(PoolRequest),
    /// Remove a storage pool by name.
    DeletePool(DeletePoolRequest),
    /// List the daemon's storage pools.
    ListPools,
    /// List the daemon's instances.
    ListInstances,
    /// Read one instance's status.
    InstanceStatus(InstanceNameRequest),
    /// Create one instance.
    CreateInstance(InstanceCreateRequest),
    /// Start one instance.
    StartInstance(InstanceNameRequest),
    /// Stop one instance gracefully.
    StopInstance(InstanceNameRequest),
    /// Stop one instance without waiting for the guest to cooperate.
    ForceStopInstance(InstanceNameRequest),
    /// Remove one instance.
    DeleteInstance(InstanceNameRequest),
}

/// One response from the Incus executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ExecutorResponse {
    /// A storage pool was created.
    Pool {
        /// The created pool.
        pool: PoolSummary,
    },
    /// The daemon's storage pools.
    Pools {
        /// Every pool the daemon reports.
        pools: Vec<PoolSummary>,
    },
    /// The daemon's instances.
    Instances {
        /// Every instance the daemon reports.
        instances: Vec<InstanceSummary>,
    },
    /// One instance's status.
    Instance {
        /// The instance status.
        instance: InstanceStatus,
    },
    /// A mutation succeeded.
    Done,
    /// The request was refused.
    Error {
        /// The structured refusal.
        error: ExecutorError,
    },
}

/// A storage pool creation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolRequest {
    /// The pool name.
    pub name: String,
    /// The Incus storage driver, from [`ALLOWED_POOL_DRIVERS`].
    pub driver: String,
    /// The absolute source directory, confined to an allowed data root.
    pub source: String,
}

/// A storage pool removal request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeletePoolRequest {
    /// The pool name.
    pub name: String,
}

/// A request that names one instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceNameRequest {
    /// The instance name.
    pub name: String,
}

/// An instance creation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceCreateRequest {
    /// The instance name.
    pub name: String,
    /// Whether the instance is a virtual machine or a container.
    pub kind: InstanceKind,
    /// The image to start from, e.g. `images:alpine/3.22`.
    pub image: String,
    /// CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The per-instance network to attach to `eth0`.
    #[serde(default)]
    pub network: Option<String>,
    /// The storage pool for the root disk; the executor's default when absent.
    #[serde(default)]
    pub pool: Option<String>,
}

/// The two instance kinds the executor accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKind {
    /// A virtual machine.
    Vm,
    /// A container.
    Container,
}

impl InstanceKind {
    /// The kind Incus expects.
    pub(crate) fn to_incus(self) -> IncusKind {
        match self {
            Self::Vm => IncusKind::VirtualMachine,
            Self::Container => IncusKind::Container,
        }
    }
}

/// An instance's observed lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceLifecycle {
    /// Being created.
    Creating,
    /// Powered on.
    Running,
    /// Powered off or frozen.
    Stopped,
    /// Failing or failed.
    Error,
    /// Being removed.
    Deleting,
    /// A status word the executor does not recognize.
    Unknown,
}

impl InstanceLifecycle {
    /// The lifecycle state for an Incus status.
    pub(crate) fn from_incus(status: IncusStatus) -> Self {
        match status {
            IncusStatus::Creating => Self::Creating,
            IncusStatus::Running => Self::Running,
            IncusStatus::Stopped => Self::Stopped,
            IncusStatus::Error => Self::Error,
            IncusStatus::Deleting => Self::Deleting,
        }
    }

    /// The lifecycle state for the status word Incus reports in list entries.
    pub(crate) fn from_word(word: &str) -> Self {
        match word {
            "Creating" => Self::Creating,
            "Running" => Self::Running,
            "Stopped" | "Frozen" => Self::Stopped,
            "Error" => Self::Error,
            "Deleting" => Self::Deleting,
            _ => Self::Unknown,
        }
    }
}

/// One storage pool as the executor reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolSummary {
    /// The pool name.
    pub name: String,
    /// The Incus storage driver.
    pub driver: String,
    /// The pool's configured source directory, when it has one.
    pub source: Option<String>,
}

/// One instance as a list reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceSummary {
    /// The instance name.
    pub name: String,
    /// Its observed lifecycle state.
    pub status: InstanceLifecycle,
}

/// One instance's status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceStatus {
    /// The instance name.
    pub name: String,
    /// Its observed lifecycle state.
    pub status: InstanceLifecycle,
    /// The memory limit Incus reports, in megabytes; zero when unset.
    pub memory_limit_mb: u64,
}

/// Validate a storage pool name at the executor boundary.
///
/// Pool names are lowercase ASCII letters, digits, `-`, or `_`, start with a
/// letter or digit, and fit in [`MAX_NAME_BYTES`].
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `field`.
pub(crate) fn validate_pool_name(field: &str, name: &str) -> Result<(), ExecutorError> {
    if name.is_empty() {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must not be empty".to_owned(),
        });
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: format!("longer than {MAX_NAME_BYTES} bytes"),
        });
    }
    let allowed = name.chars().all(|character| {
        character.is_ascii_lowercase()
            || character.is_ascii_digit()
            || matches!(character, '-' | '_')
    });
    if !allowed {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must contain only lowercase letters, digits, `-`, or `_`".to_owned(),
        });
    }
    let starts_safe = name
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_lowercase() || character.is_ascii_digit());
    if !starts_safe {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must start with a lowercase letter or digit".to_owned(),
        });
    }
    Ok(())
}

/// Validate an instance or network name at the executor boundary.
///
/// Names are ASCII letters, digits, `-`, `_`, or `.`, start with a letter or
/// digit, carry no whitespace, slash, or `..`, and fit in [`MAX_NAME_BYTES`].
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `field`.
pub(crate) fn validate_instance_name(field: &str, name: &str) -> Result<(), ExecutorError> {
    if name.is_empty() {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must not be empty".to_owned(),
        });
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: format!("longer than {MAX_NAME_BYTES} bytes"),
        });
    }
    if name.contains("..") {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must not contain `..`".to_owned(),
        });
    }
    let allowed = name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    if !allowed {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must contain only letters, digits, `-`, `_`, or `.`".to_owned(),
        });
    }
    let starts_safe = name
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_alphanumeric());
    if !starts_safe {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must start with a letter or digit".to_owned(),
        });
    }
    Ok(())
}

/// Validate a storage driver against the executor's allowlist.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `driver`.
pub(crate) fn validate_pool_driver(driver: &str) -> Result<(), ExecutorError> {
    if ALLOWED_POOL_DRIVERS.contains(&driver) {
        return Ok(());
    }
    Err(ExecutorError::Validation {
        field: "driver".to_owned(),
        reason: format!("must be one of: {}", ALLOWED_POOL_DRIVERS.join(", ")),
    })
}

/// Validate an image reference.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `image`.
pub(crate) fn validate_image(image: &str) -> Result<(), ExecutorError> {
    if image.is_empty() {
        return Err(ExecutorError::Validation {
            field: "image".to_owned(),
            reason: "must not be empty".to_owned(),
        });
    }
    if image.len() > MAX_IMAGE_BYTES {
        return Err(ExecutorError::Validation {
            field: "image".to_owned(),
            reason: format!("longer than {MAX_IMAGE_BYTES} bytes"),
        });
    }
    if image.contains("..") {
        return Err(ExecutorError::Validation {
            field: "image".to_owned(),
            reason: "must not contain `..`".to_owned(),
        });
    }
    let allowed = image.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, ':' | '/' | '.' | '-' | '_')
    });
    if !allowed {
        return Err(ExecutorError::Validation {
            field: "image".to_owned(),
            reason: "must contain only letters, digits, `:`, `/`, `.`, `-`, or `_`".to_owned(),
        });
    }
    Ok(())
}

/// Validate an instance creation request's resource limits and image.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming the first invalid field.
pub(crate) fn validate_instance_create(
    request: &InstanceCreateRequest,
) -> Result<(), ExecutorError> {
    validate_instance_name("name", &request.name)?;
    validate_image(&request.image)?;
    if request.cores == 0 || request.cores > MAX_CORES {
        return Err(ExecutorError::Validation {
            field: "cores".to_owned(),
            reason: format!("must be between 1 and {MAX_CORES}"),
        });
    }
    if request.memory_mb == 0 || request.memory_mb > MAX_MEMORY_MB {
        return Err(ExecutorError::Validation {
            field: "memory_mb".to_owned(),
            reason: format!("must be between 1 and {MAX_MEMORY_MB}"),
        });
    }
    if request.disk_gb == 0 || request.disk_gb > MAX_DISK_GB {
        return Err(ExecutorError::Validation {
            field: "disk_gb".to_owned(),
            reason: format!("must be between 1 and {MAX_DISK_GB}"),
        });
    }
    if let Some(network) = &request.network {
        validate_instance_name("network", network)?;
    }
    if let Some(pool) = &request.pool {
        validate_pool_name("pool", pool)?;
    }
    Ok(())
}
