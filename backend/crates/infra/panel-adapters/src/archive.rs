//! Local filesystem archive storage for panel and server database backups.

use std::path::{Path, PathBuf};

use leaf_kernel::archive::BackupArchiveStore;
use leaf_kernel::error::DomainError;

/// Writes backup archives under one directory on the panel host.
#[derive(Debug, Clone)]
pub struct LocalArchiveStore {
    directory: PathBuf,
}

impl LocalArchiveStore {
    /// Build the store over `directory`, created on the first write.
    #[must_use]
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }
}

fn validate_name(name: &str) -> Result<(), DomainError> {
    if name.trim().is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || Path::new(name).components().count() != 1
    {
        return Err(DomainError::validation(
            "name",
            "the archive name must be a plain file name",
        ));
    }
    Ok(())
}

#[async_trait::async_trait]
impl BackupArchiveStore for LocalArchiveStore {
    async fn store(&self, name: &str, bytes: &[u8]) -> Result<String, DomainError> {
        validate_name(name)?;
        tokio::fs::create_dir_all(&self.directory)
            .await
            .map_err(|error| DomainError::unavailable(format!("backup directory: {error}")))?;
        let path = self.directory.join(name);
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|error| DomainError::unavailable(format!("writing the archive: {error}")))?;
        Ok(path.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_paths_outside_the_backup_directory() {
        assert!(validate_name("").is_err());
        assert!(validate_name("nested/archive.sql").is_err());
        assert!(validate_name("..").is_err());
        assert!(validate_name("archive.sql").is_ok());
    }
}
