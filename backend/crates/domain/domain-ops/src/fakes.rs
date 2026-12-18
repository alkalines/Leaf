//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;

use crate::health::{DiskSpace, HealthProbe, RuntimeInfo};
use crate::logs::{LogFileName, LogLevelCounts, PanelLogFile, PanelLogStore, PanelLogUploader};

#[derive(Debug, Clone)]
struct ProbeState {
    cache_error: Option<String>,
    database_error: Option<String>,
    driver_error: Option<String>,
    driver_name: String,
    queue_error: Option<String>,
    scheduler_last_run: Option<Timestamp>,
    disk: DiskSpace,
    writable_error: Option<String>,
    migrations_error: Option<String>,
    installation_marker: bool,
    runtime: RuntimeInfo,
}

/// A [`HealthProbe`] whose outcomes each test controls.
#[derive(Debug)]
pub struct FakeHealthProbe {
    state: Mutex<ProbeState>,
}

impl FakeHealthProbe {
    /// A probe where every check passes, with the scheduler last run at `at`.
    #[must_use]
    pub fn healthy(at: Timestamp) -> Self {
        Self {
            state: Mutex::new(ProbeState {
                cache_error: None,
                database_error: None,
                driver_error: None,
                driver_name: "postgres".to_owned(),
                queue_error: None,
                scheduler_last_run: Some(at),
                disk: DiskSpace {
                    total_bytes: 100 * 1024 * 1024 * 1024,
                    free_bytes: 50 * 1024 * 1024 * 1024,
                },
                writable_error: None,
                migrations_error: None,
                installation_marker: true,
                runtime: RuntimeInfo {
                    version: "1.0.0".to_owned(),
                    extensions: vec!["postgres".to_owned(), "tls".to_owned()],
                },
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ProbeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Make the cache probe fail, or pass when `None`.
    pub fn set_cache_error(&self, error: Option<&str>) {
        self.lock().cache_error = error.map(ToOwned::to_owned);
    }

    /// Make the database probe fail, or pass when `None`.
    pub fn set_database_error(&self, error: Option<&str>) {
        self.lock().database_error = error.map(ToOwned::to_owned);
    }

    /// Make the database driver probe fail, or pass when `None`.
    pub fn set_driver_error(&self, error: Option<&str>) {
        self.lock().driver_error = error.map(ToOwned::to_owned);
    }

    /// Make the queue probe fail, or pass when `None`.
    pub fn set_queue_error(&self, error: Option<&str>) {
        self.lock().queue_error = error.map(ToOwned::to_owned);
    }

    /// Set when the scheduler last ran.
    pub fn set_scheduler_last_run(&self, last_run: Option<Timestamp>) {
        self.lock().scheduler_last_run = last_run;
    }

    /// Set the reported disk capacity.
    pub fn set_disk(&self, total_bytes: u64, free_bytes: u64) {
        self.lock().disk = DiskSpace {
            total_bytes,
            free_bytes,
        };
    }

    /// Make the writable-path probe fail, or pass when `None`.
    pub fn set_writable_error(&self, error: Option<&str>) {
        self.lock().writable_error = error.map(ToOwned::to_owned);
    }

    /// Make the migrations probe fail, or pass when `None`.
    pub fn set_migrations_error(&self, error: Option<&str>) {
        self.lock().migrations_error = error.map(ToOwned::to_owned);
    }

    /// Set whether the installation marker exists.
    pub fn set_installation_marker(&self, present: bool) {
        self.lock().installation_marker = present;
    }

    /// Set the reported runtime version and extensions.
    pub fn set_runtime(&self, version: &str, extensions: &[&str]) {
        self.lock().runtime = RuntimeInfo {
            version: version.to_owned(),
            extensions: extensions.iter().map(|item| (*item).to_owned()).collect(),
        };
    }
}

#[async_trait]
impl HealthProbe for FakeHealthProbe {
    async fn cache(&self) -> Result<(), String> {
        match &self.lock().cache_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    async fn database(&self) -> Result<(), String> {
        match &self.lock().database_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    async fn database_driver(&self) -> Result<String, String> {
        let state = self.lock();
        match &state.driver_error {
            Some(error) => Err(error.clone()),
            None => Ok(state.driver_name.clone()),
        }
    }

    async fn queue(&self) -> Result<(), String> {
        match &self.lock().queue_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    async fn scheduler_last_run(&self) -> Result<Option<Timestamp>, String> {
        Ok(self.lock().scheduler_last_run)
    }

    async fn disk(&self) -> Result<DiskSpace, String> {
        Ok(self.lock().disk)
    }

    async fn writable_paths(&self) -> Result<(), String> {
        match &self.lock().writable_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    async fn migrations(&self) -> Result<(), String> {
        match &self.lock().migrations_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    async fn installation_marker(&self) -> Result<bool, String> {
        Ok(self.lock().installation_marker)
    }

    async fn runtime(&self) -> Result<RuntimeInfo, String> {
        Ok(self.lock().runtime.clone())
    }
}

/// An in-memory [`PanelLogStore`] seeded by tests.
#[derive(Debug, Default)]
pub struct InMemoryPanelLogStore {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl InMemoryPanelLogStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Store `contents` under `name`.
    ///
    /// # Panics
    ///
    /// Panics when `name` is not a valid log file name, which would be a bug
    /// in the test seed.
    pub fn seed(&self, name: &str, contents: &str) {
        let name = LogFileName::parse(name).expect("a valid log file name");
        self.lock()
            .insert(name.as_str().to_owned(), contents.as_bytes().to_vec());
    }

    /// The stored text of `name`, when it exists.
    #[must_use]
    pub fn contents(&self, name: &str) -> Option<String> {
        self.lock()
            .get(name)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }
}

#[async_trait]
impl PanelLogStore for InMemoryPanelLogStore {
    async fn list(&self) -> Result<Vec<PanelLogFile>, DomainError> {
        let files = self.lock();
        let mut entries: Vec<PanelLogFile> = files
            .iter()
            .map(|(name, contents)| {
                let name = LogFileName::parse(name).expect("seeded names are valid");
                let text = String::from_utf8_lossy(contents);
                let size_bytes = u64::try_from(contents.len()).unwrap_or(u64::MAX);
                PanelLogFile::new(name, size_bytes, LogLevelCounts::from_text(&text))
            })
            .collect();
        entries.sort_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
        Ok(entries)
    }

    async fn tail(&self, name: &LogFileName, lines: usize) -> Result<Vec<String>, DomainError> {
        let files = self.lock();
        let contents = files
            .get(name.as_str())
            .ok_or_else(|| DomainError::not_found("log file"))?;
        let text = String::from_utf8_lossy(contents);
        let all: Vec<String> = text.lines().map(ToOwned::to_owned).collect();
        let start = all.len().saturating_sub(lines);
        Ok(all[start..].to_vec())
    }

    async fn read(&self, name: &LogFileName) -> Result<Vec<u8>, DomainError> {
        self.lock()
            .get(name.as_str())
            .cloned()
            .ok_or_else(|| DomainError::not_found("log file"))
    }

    async fn delete(&self, names: &[LogFileName]) -> Result<u32, DomainError> {
        let mut files = self.lock();
        let mut deleted = 0u32;
        for name in names {
            if files.remove(name.as_str()).is_some() {
                deleted = deleted.saturating_add(1);
            }
        }
        Ok(deleted)
    }
}

#[derive(Debug)]
struct UploaderState {
    link: String,
    failure: Option<String>,
    uploads: Vec<(String, Vec<u8>)>,
}

/// A [`PanelLogUploader`] whose link, failure, and uploads tests control.
#[derive(Debug)]
pub struct FakePanelLogUploader {
    state: Mutex<UploaderState>,
}

impl Default for FakePanelLogUploader {
    fn default() -> Self {
        Self {
            state: Mutex::new(UploaderState {
                link: "https://support.example/logs/1".to_owned(),
                failure: None,
                uploads: Vec::new(),
            }),
        }
    }
}

impl FakePanelLogUploader {
    fn lock(&self) -> std::sync::MutexGuard<'_, UploaderState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Set the link the next successful upload returns.
    pub fn set_link(&self, link: &str) {
        let mut state = self.lock();
        link.clone_into(&mut state.link);
    }

    /// Make uploads fail with `reason`, or succeed when `None`.
    pub fn set_failure(&self, reason: Option<&str>) {
        self.lock().failure = reason.map(ToOwned::to_owned);
    }

    /// Every upload attempt, as `(name, contents)`.
    #[must_use]
    pub fn uploads(&self) -> Vec<(String, Vec<u8>)> {
        self.lock().uploads.clone()
    }
}

#[async_trait]
impl PanelLogUploader for FakePanelLogUploader {
    async fn upload(&self, name: &LogFileName, contents: &[u8]) -> Result<String, DomainError> {
        let mut state = self.lock();
        state
            .uploads
            .push((name.as_str().to_owned(), contents.to_vec()));
        if let Some(failure) = &state.failure {
            return Err(DomainError::Unavailable(failure.clone()));
        }
        Ok(state.link.clone())
    }
}
