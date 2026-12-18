//! Panel database backup, restore, and repair through `pg_dump` and
//! `pg_restore`.

use std::process::Stdio;

use domain_platform::DatabaseMaintenance;
use leaf_kernel::error::DomainError;
use sea_orm::{ConnectionTrait as _, DatabaseConnection};
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

/// Runs the PostgreSQL client tools against the configured database URL.
#[derive(Clone)]
pub struct PgDatabaseMaintenance {
    database_url: String,
    connection: DatabaseConnection,
}

impl PgDatabaseMaintenance {
    /// Build the adapter over the database URL and an open connection used for
    /// repair.
    #[must_use]
    pub fn new(database_url: String, connection: DatabaseConnection) -> Self {
        Self {
            database_url,
            connection,
        }
    }
}

#[async_trait::async_trait]
impl DatabaseMaintenance for PgDatabaseMaintenance {
    async fn backup(&self) -> Result<Vec<u8>, DomainError> {
        let output = Command::new("pg_dump")
            .args([
                "--format=custom",
                "--no-owner",
                "--dbname",
                &self.database_url,
            ])
            .output()
            .await
            .map_err(|error| DomainError::unavailable(format!("pg_dump: {error}")))?;
        if !output.status.success() {
            return Err(DomainError::unavailable(format!(
                "pg_dump failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(output.stdout)
    }

    async fn restore(&self, backup: &[u8]) -> Result<(), DomainError> {
        let mut child = Command::new("pg_restore")
            .args([
                "--clean",
                "--if-exists",
                "--no-owner",
                "--dbname",
                &self.database_url,
            ])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| DomainError::unavailable(format!("pg_restore: {error}")))?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| DomainError::unavailable("pg_restore stdin"))?;
        stdin
            .write_all(backup)
            .await
            .map_err(|error| DomainError::unavailable(format!("pg_restore: {error}")))?;
        drop(stdin);
        let output = child
            .wait_with_output()
            .await
            .map_err(|error| DomainError::unavailable(format!("pg_restore: {error}")))?;
        if !output.status.success() {
            return Err(DomainError::unavailable(format!(
                "pg_restore failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(())
    }

    async fn repair(&self) -> Result<String, DomainError> {
        self.connection
            .execute_unprepared("VACUUM (ANALYZE)")
            .await
            .map_err(|error| DomainError::unavailable(format!("vacuum: {error}")))?;
        Ok("vacuum analyze completed".to_owned())
    }

    fn backup_tool_available(&self) -> bool {
        std::process::Command::new("pg_dump")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    async fn migrate(&self) -> Result<(), DomainError> {
        use sea_orm_migration::MigratorTrait as _;

        db_migration::Migrator::up(&self.connection, None)
            .await
            .map_err(|error| DomainError::unavailable(format!("migration: {error}")))
    }
}
