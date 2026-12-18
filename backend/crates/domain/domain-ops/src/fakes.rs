//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use jiff::Timestamp;

use crate::health::{DiskSpace, HealthProbe, RuntimeInfo};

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
