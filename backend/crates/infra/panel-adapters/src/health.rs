//! System health probes: database, queue, cache, disk, writable paths,
//! migrations, the installation marker, the scheduler heartbeat, and runtime.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use db_migration::Migrator;
use domain_ops::{DiskSpace, HealthProbe, RuntimeInfo};
use jiff::Timestamp;
use sea_orm::{ConnectionTrait as _, DatabaseBackend, DatabaseConnection, Statement};
use sea_orm_migration::MigratorTrait as _;

/// The runtime extensions compiled into the panel binary.
const RUNTIME_EXTENSIONS: &[&str] = &["postgres", "tls", "tokio"];

/// Probes the panel's real backing services and filesystem.
pub struct SystemHealthProbe {
    connection: DatabaseConnection,
    data_dir: PathBuf,
    writable_paths: Vec<PathBuf>,
    installation_marker: PathBuf,
    scheduler_marker: PathBuf,
    cache: Mutex<BTreeMap<String, String>>,
}

impl SystemHealthProbe {
    /// Build the probe for a connection, data directory, PKI directory, and
    /// configured installation marker path.
    #[must_use]
    pub fn new(
        connection: DatabaseConnection,
        data_dir: impl Into<PathBuf>,
        pki_dir: impl Into<PathBuf>,
        installation_marker: impl Into<PathBuf>,
    ) -> Self {
        let data_dir = data_dir.into();
        let pki_dir = pki_dir.into();
        Self {
            connection,
            installation_marker: installation_marker.into(),
            scheduler_marker: data_dir.join("scheduler.last-run"),
            writable_paths: vec![data_dir.clone(), pki_dir],
            data_dir,
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    async fn query(&self, sql: &str) -> Result<(), String> {
        self.connection
            .query_one_raw(Statement::from_string(
                DatabaseBackend::Postgres,
                sql.to_owned(),
            ))
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn read_disk_space(&self) -> Result<DiskSpace, String> {
        let disks = sysinfo::Disks::new_with_refreshed_list()
            .map_err(|error| format!("reading disks: {error}"))?;
        let target =
            std::fs::canonicalize(&self.data_dir).unwrap_or_else(|_| self.data_dir.clone());
        let disk = disks
            .iter()
            .filter(|disk| target.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len())
            .ok_or_else(|| format!("no filesystem contains {}", self.data_dir.display()))?;
        Ok(DiskSpace {
            total_bytes: disk.total_space(),
            free_bytes: disk.available_space(),
        })
    }

    fn verify_writable_paths(&self) -> Result<(), String> {
        for path in &self.writable_paths {
            write_probe(path)
                .map_err(|error| format!("{} is not writable: {error}", path.display()))?;
        }
        Ok(())
    }

    fn read_scheduler_last_run(&self) -> Result<Option<Timestamp>, String> {
        let contents = match std::fs::read_to_string(&self.scheduler_marker) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(format!("reading the scheduler heartbeat: {error}"));
            }
        };
        contents
            .trim()
            .parse::<Timestamp>()
            .map(Some)
            .map_err(|error| format!("the scheduler heartbeat is malformed: {error}"))
    }
}

fn write_probe(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let file = path.join(format!(".health-write-{}", std::process::id()));
    std::fs::write(&file, b"ok")?;
    std::fs::remove_file(file)
}

#[async_trait]
impl HealthProbe for SystemHealthProbe {
    async fn cache(&self) -> Result<(), String> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.insert("health".to_owned(), "ok".to_owned());
        let value = cache.remove("health");
        if value.as_deref() == Some("ok") {
            Ok(())
        } else {
            Err("the in-memory cache lost a value".to_owned())
        }
    }

    async fn database(&self) -> Result<(), String> {
        self.query("SELECT 1").await
    }

    async fn database_driver(&self) -> Result<String, String> {
        match self.connection.get_database_backend() {
            DatabaseBackend::Postgres => Ok("postgres".to_owned()),
            other => Err(format!("unsupported database backend: {other:?}")),
        }
    }

    async fn queue(&self) -> Result<(), String> {
        self.query("SELECT 1 FROM apalis.jobs LIMIT 1").await
    }

    async fn scheduler_last_run(&self) -> Result<Option<Timestamp>, String> {
        self.read_scheduler_last_run()
    }

    async fn disk(&self) -> Result<DiskSpace, String> {
        self.read_disk_space()
    }

    async fn writable_paths(&self) -> Result<(), String> {
        self.verify_writable_paths()
    }

    async fn migrations(&self) -> Result<(), String> {
        let pending = Migrator::get_pending_migrations_read_only(&self.connection)
            .await
            .map_err(|error| error.to_string())?;
        if pending.is_empty() {
            Ok(())
        } else {
            Err(format!("{} pending migration(s)", pending.len()))
        }
    }

    async fn installation_marker(&self) -> Result<bool, String> {
        Ok(self.installation_marker.exists())
    }

    async fn runtime(&self) -> Result<RuntimeInfo, String> {
        Ok(RuntimeInfo {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            extensions: RUNTIME_EXTENSIONS
                .iter()
                .map(|extension| (*extension).to_owned())
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn installation_marker_uses_the_configured_path() {
        let root = std::env::temp_dir().join(format!("leaf-health-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("temp dir");
        let marker = root.join("custom-installed");
        std::fs::write(&marker, b"installed").expect("marker");
        let probe = SystemHealthProbe::new(DatabaseConnection::default(), &root, &root, &marker);

        assert!(
            probe
                .installation_marker()
                .await
                .expect("the marker check runs")
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
    }
}
