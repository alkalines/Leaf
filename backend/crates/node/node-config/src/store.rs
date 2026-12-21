//! Persistent node configuration store with local validation and atomic writes.

use crate::model::SCHEMA_VERSION;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::Timestamp;

use crate::document::DesiredConfig;
use crate::error::{ConfigError, FieldError, desired_validation_error};
use crate::model::{AppliedState, BootstrapConfig, NodeConfig, SubsystemStatuses};

/// Counter that keeps temporary file names unique within one process.
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Outcome of applying a desired configuration revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// The revision was validated, applied, and persisted.
    Applied {
        /// The applied revision.
        revision: u64,
        /// The digest of the applied document.
        digest: String,
    },
    /// The revision and digest match the applied revision; nothing changed.
    Unchanged {
        /// The already-applied revision.
        revision: u64,
        /// The digest of the already-applied document.
        digest: String,
    },
}

/// Result of checking a desired revision before subsystem work starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApplyPrecheck {
    /// The revision and digest are already applied; nothing to do.
    Unchanged {
        /// The already-applied revision.
        revision: u64,
        /// The digest of the already-applied document.
        digest: String,
    },
    /// The revision is newer and valid; the caller may apply its subsystems.
    Ready {
        /// The last accepted desired document, if any.
        previous: Option<DesiredConfig>,
    },
    /// The document failed local validation.
    Invalid {
        /// Structured field errors describing every rejected field.
        errors: Vec<FieldError>,
    },
}

/// Outcome of replacing the node-owned bootstrap section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootstrapOutcome {
    /// The bootstrap section already matched; nothing changed.
    Unchanged,
    /// The bootstrap section changed and takes effect after a restart.
    RestartRequired,
}

/// Immutable view of the accepted node configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSnapshot {
    schema_version: u32,
    bootstrap: BootstrapConfig,
    desired: Option<DesiredConfig>,
    applied: AppliedState,
}

impl ConfigSnapshot {
    /// The schema version of the configuration file.
    #[must_use]
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// The node-owned bootstrap section.
    #[must_use]
    pub fn bootstrap(&self) -> &BootstrapConfig {
        &self.bootstrap
    }

    /// The last accepted desired document, if any.
    #[must_use]
    pub fn desired(&self) -> Option<&DesiredConfig> {
        self.desired.as_ref()
    }

    /// The applied-revision bookkeeping.
    #[must_use]
    pub fn applied(&self) -> &AppliedState {
        &self.applied
    }

    /// The applied desired revision.
    #[must_use]
    pub fn applied_revision(&self) -> u64 {
        self.applied.revision()
    }

    /// The digest of the applied desired revision.
    #[must_use]
    pub fn applied_digest(&self) -> &str {
        self.applied.digest()
    }

    /// Builds a snapshot carrying `bootstrap` with no accepted desired
    /// revision yet.
    #[must_use]
    pub fn from_bootstrap(bootstrap: BootstrapConfig) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            bootstrap,
            desired: None,
            applied: AppliedState::initial(),
        }
    }

    /// Records `desired` as the accepted and applied document.
    ///
    /// The snapshot stores the document with its computed digest and records
    /// the same revision and digest as applied. Used to build static snapshots
    /// for consumers whose constructors take concrete settings.
    #[must_use]
    pub fn with_desired(mut self, mut desired: DesiredConfig) -> Self {
        let digest = desired.digest();
        let revision = desired.revision();
        desired.set_digest(digest.clone());
        self.desired = Some(desired);
        self.applied = AppliedState::recorded(revision, digest);
        self
    }

    /// Builds a snapshot from a stored configuration.
    fn from_config(config: &NodeConfig) -> Self {
        Self {
            schema_version: config.schema_version(),
            bootstrap: config.bootstrap().clone(),
            desired: config.desired().cloned(),
            applied: config.applied().clone(),
        }
    }
}

/// Thread-safe owner of the node-local configuration file.
///
/// The store serializes applies behind an internal lock, validates desired
/// documents locally, and replaces the file through a temporary file, fsync,
/// and rename so an interrupted write leaves the previous file intact.
#[derive(Debug)]
pub struct NodeConfigStore {
    path: PathBuf,
    state: RwLock<NodeConfig>,
}

impl NodeConfigStore {
    /// Opens the configuration file, or starts from `bootstrap` when the file
    /// does not exist yet.
    ///
    /// A missing file is not created until [`Self::save`] or an apply method
    /// runs. An existing file is never overwritten by opening it.
    ///
    /// # Errors
    /// Returns [`ConfigError::Io`] when an existing file cannot be read,
    /// [`ConfigError::Yaml`] when it is not valid YAML,
    /// [`ConfigError::UnsupportedSchemaVersion`] when its schema version is
    /// not [`crate::SCHEMA_VERSION`], or a validation error when the stored
    /// bootstrap or desired section is invalid.
    pub fn open_or_init(
        path: impl Into<PathBuf>,
        bootstrap: BootstrapConfig,
    ) -> Result<Self, ConfigError> {
        let path = path.into();
        let bootstrap_errors = bootstrap.validate_fields();
        if !bootstrap_errors.is_empty() {
            return Err(ConfigError::InvalidBootstrap {
                errors: bootstrap_errors,
            });
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path,
                    state: RwLock::new(NodeConfig::new(bootstrap)),
                });
            }
            Err(error) => return Err(ConfigError::Io(error)),
        };
        let mut config: NodeConfig = serde_yaml::from_str(&text)?;
        config.validate()?;
        config.refresh_desired_digest();
        Ok(Self {
            path,
            state: RwLock::new(config),
        })
    }

    /// The configuration file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns an immutable snapshot of the current configuration.
    #[must_use]
    pub fn snapshot(&self) -> ConfigSnapshot {
        let config = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ConfigSnapshot::from_config(&config)
    }

    /// Returns a copy of the node-owned bootstrap section.
    #[must_use]
    pub fn bootstrap_snapshot(&self) -> BootstrapConfig {
        let config = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        config.bootstrap().clone()
    }

    /// Persists the current configuration atomically.
    ///
    /// # Errors
    /// Returns [`ConfigError::Io`] when the temporary file, rename, or
    /// directory sync fails, [`ConfigError::Yaml`] when the configuration
    /// cannot be serialized, or [`ConfigError::LockPoisoned`] when another
    /// writer panicked while holding the lock.
    pub fn save(&self) -> Result<(), ConfigError> {
        let guard = self.state.read().map_err(|_| ConfigError::LockPoisoned)?;
        self.persist(&guard)
    }

    /// Replaces the node-owned bootstrap section and persists it.
    ///
    /// Bootstrap changes take effect only after a restart; the outcome reports
    /// [`BootstrapOutcome::RestartRequired`] when the section changed.
    ///
    /// # Errors
    /// Returns validation errors when `bootstrap` is invalid, or persistence
    /// and lock errors when the new file cannot be written. A failed write
    /// leaves both the in-memory and on-disk configuration unchanged.
    pub fn set_bootstrap(
        &self,
        bootstrap: BootstrapConfig,
    ) -> Result<BootstrapOutcome, ConfigError> {
        let bootstrap_errors = bootstrap.validate_fields();
        if !bootstrap_errors.is_empty() {
            return Err(ConfigError::InvalidBootstrap {
                errors: bootstrap_errors,
            });
        }
        let mut guard = self.state.write().map_err(|_| ConfigError::LockPoisoned)?;
        if guard.bootstrap() == &bootstrap {
            return Ok(BootstrapOutcome::Unchanged);
        }
        let previous = guard.clone();
        guard.replace_bootstrap(bootstrap);
        if let Err(error) = self.persist(&guard) {
            *guard = previous;
            return Err(error);
        }
        Ok(BootstrapOutcome::RestartRequired)
    }

    /// Validates, applies, and persists a desired configuration revision.
    ///
    /// A revision must be newer than the applied revision. Re-applying the
    /// applied revision with the same digest returns
    /// [`ApplyOutcome::Unchanged`]. On any error the previous desired document,
    /// applied bookkeeping, and file stay untouched.
    ///
    /// # Errors
    /// Returns [`ConfigError::RevisionConflict`] for an older revision or a
    /// same revision with another digest, validation errors
    /// ([`ConfigError::InvalidDesired`] or [`ConfigError::RestartRequired`]),
    /// and persistence or lock errors.
    pub fn apply_desired(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
    ) -> Result<ApplyOutcome, ConfigError> {
        self.commit_applied(desired, now, SubsystemStatuses::all_applied())
    }

    /// Checks a desired revision against the applied state and validates it
    /// against the previous accepted document before subsystem work starts.
    ///
    /// # Errors
    /// Returns [`ConfigError::RevisionConflict`] for an older revision or a
    /// same revision with another digest, and [`ConfigError::LockPoisoned`]
    /// when another writer panicked while holding the lock. Validation
    /// failures are returned as [`ApplyPrecheck::Invalid`].
    pub(crate) fn precheck_desired(
        &self,
        desired: &DesiredConfig,
    ) -> Result<ApplyPrecheck, ConfigError> {
        let digest = desired.digest();
        let guard = self.state.read().map_err(|_| ConfigError::LockPoisoned)?;
        let applied = guard.applied();
        if applied.revision() == desired.revision() && applied.digest() == digest.as_str() {
            return Ok(ApplyPrecheck::Unchanged {
                revision: desired.revision(),
                digest,
            });
        }
        if desired.revision() <= applied.revision() {
            return Err(ConfigError::RevisionConflict {
                pushed: desired.revision(),
                current: applied.revision(),
            });
        }
        let previous = guard.desired().cloned();
        if let Err(errors) = desired.validate(previous.as_ref()) {
            return Ok(ApplyPrecheck::Invalid { errors });
        }
        Ok(ApplyPrecheck::Ready { previous })
    }

    /// Validates, applies, and persists a desired revision with per-subsystem
    /// statuses, replacing the file atomically.
    ///
    /// # Errors
    /// Returns [`ConfigError::RevisionConflict`] when the revision became
    /// stale before commit, validation errors, and persistence or lock errors.
    /// On error the current configuration and file stay unchanged.
    pub(crate) fn commit_applied(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
        subsystems: SubsystemStatuses,
    ) -> Result<ApplyOutcome, ConfigError> {
        let digest = desired.digest();
        let mut guard = self.state.write().map_err(|_| ConfigError::LockPoisoned)?;
        let applied = guard.applied();
        if applied.revision() == desired.revision() && applied.digest() == digest.as_str() {
            return Ok(ApplyOutcome::Unchanged {
                revision: desired.revision(),
                digest,
            });
        }
        if desired.revision() <= applied.revision() {
            return Err(ConfigError::RevisionConflict {
                pushed: desired.revision(),
                current: applied.revision(),
            });
        }
        let previous = guard.desired().cloned();
        desired
            .validate(previous.as_ref())
            .map_err(desired_validation_error)?;
        let revision = desired.revision();
        let mut accepted = desired;
        accepted.set_digest(digest.clone());
        let mut next = guard.clone();
        next.set_desired(Some(accepted));
        next.set_applied(
            AppliedState::applied(revision, digest.clone(), now).with_subsystems(subsystems),
        );
        self.persist(&next)?;
        *guard = next;
        Ok(ApplyOutcome::Applied { revision, digest })
    }

    /// Replaces the recorded per-subsystem statuses of the current applied
    /// revision and persists them atomically, keeping the accepted desired
    /// document unchanged.
    ///
    /// # Errors
    /// Returns persistence or lock errors; on error the file and in-memory
    /// state stay unchanged.
    pub(crate) fn record_applied_statuses(
        &self,
        subsystems: SubsystemStatuses,
    ) -> Result<(), ConfigError> {
        let mut guard = self.state.write().map_err(|_| ConfigError::LockPoisoned)?;
        let applied = guard.applied().clone().with_subsystems(subsystems);
        let mut next = guard.clone();
        next.set_applied(applied);
        self.persist(&next)?;
        *guard = next;
        Ok(())
    }

    /// Replaces the whole configuration after validating it and persists it
    /// atomically.
    ///
    /// # Errors
    /// Returns [`ConfigError::UnsupportedSchemaVersion`] when `config` carries
    /// another schema version, validation errors for the bootstrap or desired
    /// section, and persistence or lock errors. On error the current
    /// configuration and file stay unchanged.
    pub fn replace_config(&self, config: NodeConfig) -> Result<(), ConfigError> {
        let mut next = config;
        next.validate()?;
        next.refresh_desired_digest();
        let mut guard = self.state.write().map_err(|_| ConfigError::LockPoisoned)?;
        self.persist(&next)?;
        *guard = next;
        Ok(())
    }

    /// Serializes and atomically writes `config` to the store path.
    fn persist(&self, config: &NodeConfig) -> Result<(), ConfigError> {
        let text = serde_yaml::to_string(config)?;
        write_atomically(&self.path, text.as_bytes())
    }
}

/// Replaces `path` through a temporary file in the same directory, an fsync of
/// the file, a rename over the target, and an fsync of the directory.
fn write_atomically(path: &Path, contents: &[u8]) -> Result<(), ConfigError> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        ConfigError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "configuration path has no file name",
        ))
    })?;
    let (temp_path, mut file) = create_temp_file(directory, file_name)?;
    let result = finish_atomic_write(&temp_path, path, directory, &mut file, contents);
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result.map_err(ConfigError::Io)
}

/// Writes `contents` to the temporary file and moves it over the target.
fn finish_atomic_write(
    temp_path: &Path,
    target: &Path,
    directory: &Path,
    file: &mut File,
    contents: &[u8],
) -> io::Result<()> {
    file.write_all(contents)?;
    file.sync_all()?;
    fs::rename(temp_path, target)?;
    // Sync the directory so the rename itself survives a crash.
    File::open(directory)?.sync_all()
}

/// Creates a fresh temporary file next to the target.
fn create_temp_file(directory: &Path, file_name: &OsStr) -> io::Result<(PathBuf, File)> {
    for _ in 0..16 {
        let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(
            ".{}.tmp-{}-{counter}",
            file_name.to_string_lossy(),
            std::process::id()
        );
        let temp_path = directory.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => return Ok((temp_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary configuration file",
    ))
}
