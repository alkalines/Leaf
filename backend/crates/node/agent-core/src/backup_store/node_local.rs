//! Node-local backup store: archives under a configured directory.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tokio::fs;

use super::{BackupStoreAdapter, parse_location, parse_prefix};
use crate::backups::BackupStore;

/// The configuration key naming the base directory on the node.
pub const NODE_LOCAL_DIRECTORY: &str = "directory";

/// Archives kept under one directory on the node.
#[derive(Debug, Clone)]
pub struct NodeLocalBackupStore {
    directory: PathBuf,
}

impl NodeLocalBackupStore {
    /// Build the adapter from a store descriptor's configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the `directory` entry is
    /// missing or blank.
    pub fn from_store(store: &BackupStore) -> Result<Self, DomainError> {
        let directory = store
            .configuration()
            .get(NODE_LOCAL_DIRECTORY)
            .map_or("", String::as_str)
            .trim();
        if directory.is_empty() {
            return Err(DomainError::validation(
                NODE_LOCAL_DIRECTORY,
                "must not be blank",
            ));
        }
        Ok(Self {
            directory: PathBuf::from(directory),
        })
    }

    fn path_for(&self, location: &str) -> Result<PathBuf, DomainError> {
        Ok(self.directory.join(parse_location(location)?))
    }

    async fn canonical_root(&self, create: bool) -> Result<PathBuf, DomainError> {
        if create {
            fs::create_dir_all(&self.directory)
                .await
                .map_err(|error| store_error(&error))?;
        }
        fs::canonicalize(&self.directory)
            .await
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => DomainError::not_found("backup archive"),
                _ => store_error(&error),
            })
    }
}

#[async_trait]
impl BackupStoreAdapter for NodeLocalBackupStore {
    async fn put(&self, location: &str, bytes: &[u8]) -> Result<(), DomainError> {
        let path = self.path_for(location)?;
        let root = self.canonical_root(true).await?;
        let Some(file_name) = path.file_name() else {
            return Err(DomainError::validation("location", "must name an archive"));
        };
        let Some(parent) = path.parent() else {
            return Err(DomainError::validation("location", "must name an archive"));
        };
        fs::create_dir_all(parent)
            .await
            .map_err(|error| store_error(&error))?;
        let parent = fs::canonicalize(parent)
            .await
            .map_err(|error| store_error(&error))?;
        if !parent.starts_with(&root) {
            return Err(DomainError::validation(
                "location",
                "escapes the store directory",
            ));
        }
        let target = parent.join(file_name);
        match fs::symlink_metadata(&target).await {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(DomainError::validation(
                    "location",
                    "must not name a symbolic link",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(store_error(&error)),
        }
        fs::write(&target, bytes)
            .await
            .map_err(|error| store_error(&error))
    }

    async fn get(&self, location: &str) -> Result<Vec<u8>, DomainError> {
        let path = self.path_for(location)?;
        let root = self.canonical_root(false).await?;
        let target = self.confined(&root, &path).await?;
        fs::read(&target).await.map_err(|error| match error.kind() {
            ErrorKind::NotFound => DomainError::not_found("backup archive"),
            _ => store_error(&error),
        })
    }

    async fn delete(&self, location: &str) -> Result<(), DomainError> {
        let path = self.path_for(location)?;
        let root = self.canonical_root(false).await?;
        let target = self.confined(&root, &path).await?;
        fs::remove_file(&target)
            .await
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => DomainError::not_found("backup archive"),
                _ => store_error(&error),
            })
    }

    async fn list(&self, prefix: &str) -> Result<Vec<String>, DomainError> {
        let prefix = parse_prefix(prefix)?;
        let root = match fs::canonicalize(&self.directory).await {
            Ok(root) => root,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(store_error(&error)),
        };

        let mut locations = Vec::new();
        let mut pending = vec![root.clone()];
        while let Some(directory) = pending.pop() {
            let mut entries = fs::read_dir(&directory)
                .await
                .map_err(|error| store_error(&error))?;
            while let Some(entry) = entries
                .next_entry()
                .await
                .map_err(|error| store_error(&error))?
            {
                let kind = entry
                    .file_type()
                    .await
                    .map_err(|error| store_error(&error))?;
                if kind.is_dir() {
                    pending.push(entry.path());
                } else if kind.is_file()
                    && let Some(location) = relative_location(&root, &entry.path())
                    && location.starts_with(&prefix)
                {
                    locations.push(location);
                }
            }
        }
        locations.sort();
        Ok(locations)
    }
}

impl NodeLocalBackupStore {
    async fn confined(&self, root: &Path, path: &Path) -> Result<PathBuf, DomainError> {
        let target = fs::canonicalize(path)
            .await
            .map_err(|error| match error.kind() {
                ErrorKind::NotFound => DomainError::not_found("backup archive"),
                _ => store_error(&error),
            })?;
        if !target.starts_with(root) {
            return Err(DomainError::validation(
                "location",
                "escapes the store directory",
            ));
        }
        Ok(target)
    }
}

fn relative_location(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts = relative
        .components()
        .map(|component| component.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    Some(parts.join("/"))
}

fn store_error(error: &std::io::Error) -> DomainError {
    DomainError::unavailable(format!("backup store: {error}"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Arc;

    use super::*;
    use crate::backup_store::run_backup_store_contract;
    use crate::backup_store::test_support::TempDirectory;
    use crate::backups::STORE_NODE_LOCAL;

    fn configuration(directory: &Path) -> BTreeMap<String, String> {
        BTreeMap::from([(
            NODE_LOCAL_DIRECTORY.to_owned(),
            directory.to_string_lossy().into_owned(),
        )])
    }

    #[tokio::test]
    async fn the_node_local_adapter_honours_the_store_contract() {
        let temp = TempDirectory::new("contract");
        let store = BackupStore::new(
            STORE_NODE_LOCAL,
            configuration(&temp.path().join("archives")),
            "",
        )
        .expect("a store");
        let adapter: Arc<dyn BackupStoreAdapter> =
            Arc::new(NodeLocalBackupStore::from_store(&store).expect("an adapter"));

        run_backup_store_contract(move || adapter.clone()).await;
    }

    #[test]
    fn node_local_configuration_is_validated() {
        for configuration in [
            BTreeMap::new(),
            BTreeMap::from([(NODE_LOCAL_DIRECTORY.to_owned(), "  ".to_owned())]),
        ] {
            let store = BackupStore::new(STORE_NODE_LOCAL, configuration, "").expect("a store");
            let error = NodeLocalBackupStore::from_store(&store).expect_err("a missing directory");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == NODE_LOCAL_DIRECTORY),
                "{error}"
            );
        }
    }

    #[tokio::test]
    async fn node_local_missing_store_lists_empty_and_reports_missing_archives() {
        let temp = TempDirectory::new("missing");
        let store = BackupStore::new(
            STORE_NODE_LOCAL,
            configuration(&temp.path().join("absent")),
            "",
        )
        .expect("a store");
        let adapter = NodeLocalBackupStore::from_store(&store).expect("an adapter");

        assert_eq!(
            adapter.list("").await.expect("listing the absent store"),
            Vec::<String>::new()
        );
        let error = adapter
            .get("backups/one.tar.gz")
            .await
            .expect_err("a missing archive");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn node_local_write_failures_map_to_unavailable() {
        let temp = TempDirectory::new("blocked");
        let file = temp.path().join("not-a-directory");
        std::fs::write(&file, b"x").expect("a blocking file");
        let store = BackupStore::new(STORE_NODE_LOCAL, configuration(&file), "").expect("a store");
        let adapter = NodeLocalBackupStore::from_store(&store).expect("an adapter");

        let error = adapter
            .put("backups/one.tar.gz", b"bytes")
            .await
            .expect_err("the store root is a file");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn node_local_refuses_symlinks_outside_the_store() {
        let temp = TempDirectory::new("symlink");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&outside).expect("the outside directory");
        std::fs::write(outside.join("secret.txt"), b"secret").expect("the secret");
        let root = temp.path().join("store");
        std::fs::create_dir_all(&root).expect("the store directory");
        std::os::unix::fs::symlink(&outside, root.join("escape")).expect("the symlink");

        let store = BackupStore::new(STORE_NODE_LOCAL, configuration(&root), "").expect("a store");
        let adapter = NodeLocalBackupStore::from_store(&store).expect("an adapter");

        let error = adapter
            .get("escape/secret.txt")
            .await
            .expect_err("a symlink read escapes the store");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
        let error = adapter
            .put("escape/written.txt", b"x")
            .await
            .expect_err("a symlink write escapes the store");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
        assert!(!outside.join("written.txt").exists());
    }
}
