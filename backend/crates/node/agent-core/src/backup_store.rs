//! Archive storage adapters for backup stores and their contract suite.
//!
//! A [`BackupStore`] descriptor from the protocol names a schema, the
//! configuration the node needs to reach it, and the archive location.
//! [`BackupStores`] selects the adapter that serves the schema;
//! [`NodeLocalBackupStore`] keeps archives on the node's filesystem and
//! [`S3BackupStore`] stores them in an S3-compatible bucket.

mod node_local;
mod s3;

pub use node_local::{NODE_LOCAL_DIRECTORY, NodeLocalBackupStore};
pub use s3::{
    ReqwestS3Transport, S3_ACCESS_KEY, S3_BUCKET, S3_DEFAULT_REGION, S3_ENDPOINT, S3_REGION,
    S3_SECRET_KEY, S3_SESSION_TOKEN, S3BackupStore, S3Request, S3Response, S3Transport,
};

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::backups::{BackupStore, STORE_NODE_LOCAL, STORE_S3};

/// One archive storage backend bound to a store's configuration.
#[async_trait]
pub trait BackupStoreAdapter: Send + Sync {
    /// Write `bytes` at `location`, creating parent entries and replacing an
    /// existing archive.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location or
    /// [`DomainError::Unavailable`] when the store cannot write.
    async fn put(&self, location: &str, bytes: &[u8]) -> Result<(), DomainError>;

    /// Read the archive at `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location,
    /// [`DomainError::NotFound`] when no archive exists there, or
    /// [`DomainError::Unavailable`] when the store cannot read.
    async fn get(&self, location: &str) -> Result<Vec<u8>, DomainError>;

    /// Delete the archive at `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location,
    /// [`DomainError::NotFound`] when no archive exists there, or
    /// [`DomainError::Unavailable`] when the store cannot delete.
    async fn delete(&self, location: &str) -> Result<(), DomainError>;

    /// List archive locations under `prefix` in lexicographic order. An empty
    /// prefix lists every archive.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe prefix or
    /// [`DomainError::Unavailable`] when the store cannot list.
    async fn list(&self, prefix: &str) -> Result<Vec<String>, DomainError>;
}

type Factory =
    Arc<dyn Fn(&BackupStore) -> Result<Arc<dyn BackupStoreAdapter>, DomainError> + Send + Sync>;

/// Selects the adapter that serves a store schema.
#[derive(Clone, Default)]
pub struct BackupStores {
    factories: BTreeMap<String, Factory>,
}

impl BackupStores {
    /// Build a registry with the node-local and S3 adapters registered.
    #[must_use]
    pub fn new() -> Self {
        let mut stores = Self::default();
        stores.factories.insert(
            STORE_NODE_LOCAL.to_owned(),
            Arc::new(|store| {
                let adapter = NodeLocalBackupStore::from_store(store)?;
                Ok(Arc::new(adapter) as Arc<dyn BackupStoreAdapter>)
            }),
        );
        stores.factories.insert(
            STORE_S3.to_owned(),
            Arc::new(|store| {
                let adapter = S3BackupStore::from_store(store)?;
                Ok(Arc::new(adapter) as Arc<dyn BackupStoreAdapter>)
            }),
        );
        stores
    }

    /// Register an adapter for another schema, such as an extension adapter.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `schema` is blank, or
    /// [`DomainError::Conflict`] when the schema is already registered.
    pub fn register<F>(&mut self, schema: impl Into<String>, factory: F) -> Result<(), DomainError>
    where
        F: Fn(&BackupStore) -> Result<Arc<dyn BackupStoreAdapter>, DomainError>
            + Send
            + Sync
            + 'static,
    {
        let schema = schema.into();
        if schema.trim().is_empty() {
            return Err(DomainError::validation("schema", "must not be blank"));
        }
        if self.factories.contains_key(&schema) {
            return Err(DomainError::conflict(format!(
                "backup store schema `{schema}` is already registered"
            )));
        }
        self.factories.insert(schema, Arc::new(factory));
        Ok(())
    }

    /// Open the adapter selected by the store's schema.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no adapter is registered for
    /// the schema, or the adapter's own configuration validation failure.
    pub fn open(&self, store: &BackupStore) -> Result<Arc<dyn BackupStoreAdapter>, DomainError> {
        let factory = self.factories.get(store.schema()).ok_or_else(|| {
            DomainError::unsupported(format!("backup store schema `{}`", store.schema()))
        })?;
        factory(store)
    }
}

/// Run the [`BackupStoreAdapter`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_store_contract(build: impl Fn() -> Arc<dyn BackupStoreAdapter>) {
    let store = build();
    contract_round_trip(store.as_ref()).await;
    contract_missing_and_delete(store.as_ref()).await;
    contract_rejects_unsafe_locations(store.as_ref()).await;
}

async fn contract_round_trip(store: &dyn BackupStoreAdapter) {
    store
        .put("backups/one.tar.gz", b"first")
        .await
        .expect("storing an archive");
    assert_eq!(
        store
            .get("backups/one.tar.gz")
            .await
            .expect("reading the archive"),
        b"first"
    );

    store
        .put("backups/one.tar.gz", b"second")
        .await
        .expect("replacing an archive");
    assert_eq!(
        store
            .get("backups/one.tar.gz")
            .await
            .expect("reading the replacement"),
        b"second"
    );

    store
        .put("other/two.tar.gz", b"two")
        .await
        .expect("storing a second archive");
    assert_eq!(
        store.list("backups/").await.expect("listing a prefix"),
        vec!["backups/one.tar.gz".to_owned()]
    );
    let all = store.list("").await.expect("listing the store");
    assert!(all.contains(&"backups/one.tar.gz".to_owned()));
    assert!(all.contains(&"other/two.tar.gz".to_owned()));
}

async fn contract_missing_and_delete(store: &dyn BackupStoreAdapter) {
    let missing = store
        .get("backups/missing.tar.gz")
        .await
        .expect_err("a missing archive cannot be read");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
    let missing = store
        .delete("backups/missing.tar.gz")
        .await
        .expect_err("a missing archive cannot be deleted");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");

    store
        .delete("backups/one.tar.gz")
        .await
        .expect("deleting an archive");
    let gone = store
        .get("backups/one.tar.gz")
        .await
        .expect_err("a deleted archive is gone");
    assert!(matches!(gone, DomainError::NotFound { .. }), "{gone}");
    let gone = store
        .delete("backups/one.tar.gz")
        .await
        .expect_err("a deleted archive cannot be deleted again");
    assert!(matches!(gone, DomainError::NotFound { .. }), "{gone}");
}

async fn contract_rejects_unsafe_locations(store: &dyn BackupStoreAdapter) {
    for bad in [
        "",
        "  ",
        "../escape.tar.gz",
        "/../escape.tar.gz",
        "a/../../escape.tar.gz",
        "a/./b.tar.gz",
        "a//b.tar.gz",
        "a\\b.tar.gz",
        "a\0b.tar.gz",
        "a:b.tar.gz",
        "C:/escape.tar.gz",
        "backups/",
    ] {
        let put = store
            .put(bad, b"x")
            .await
            .expect_err("an unsafe location cannot be written");
        assert!(
            matches!(put, DomainError::Validation { .. }),
            "put `{bad}`: {put}"
        );
        let get = store
            .get(bad)
            .await
            .expect_err("an unsafe location cannot be read");
        assert!(
            matches!(get, DomainError::Validation { .. }),
            "get `{bad}`: {get}"
        );
        let delete = store
            .delete(bad)
            .await
            .expect_err("an unsafe location cannot be deleted");
        assert!(
            matches!(delete, DomainError::Validation { .. }),
            "delete `{bad}`: {delete}"
        );
    }
    for bad in ["../escape", "/../escape", "a/../../escape", "a\\b"] {
        let error = store
            .list(bad)
            .await
            .expect_err("an unsafe prefix cannot be listed");
        assert!(
            matches!(error, DomainError::Validation { .. }),
            "list `{bad}`: {error}"
        );
    }
}

/// Normalize an archive location inside a store, rejecting traversal.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the location is blank, unsafe, or
/// names a directory.
pub(crate) fn parse_location(location: &str) -> Result<String, DomainError> {
    normalize("location", location, false)
}

/// Normalize a list prefix; an empty prefix lists the whole store.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the prefix is unsafe.
pub(crate) fn parse_prefix(prefix: &str) -> Result<String, DomainError> {
    if prefix.is_empty() {
        return Ok(String::new());
    }
    normalize("prefix", prefix, true)
}

fn normalize(
    field: &'static str,
    raw: &str,
    allow_trailing_slash: bool,
) -> Result<String, DomainError> {
    if raw.trim().is_empty() {
        return Err(DomainError::validation(field, "must not be blank"));
    }
    if raw.contains('\0') || raw.contains('\\') || raw.contains(':') {
        return Err(DomainError::validation(
            field,
            "must not contain a NUL byte, a colon, or a backslash",
        ));
    }

    let trimmed = raw.trim_start_matches('/');
    let trailing_slash = trimmed.ends_with('/');
    if trailing_slash && !allow_trailing_slash {
        return Err(DomainError::validation(field, "must name an archive"));
    }
    let trimmed = trimmed.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(DomainError::validation(field, "must not be blank"));
    }

    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        match part {
            "" => {
                return Err(DomainError::validation(
                    field,
                    "must not contain an empty segment",
                ));
            }
            "." | ".." => {
                return Err(DomainError::validation(
                    field,
                    "must not contain traversal segments",
                ));
            }
            other => parts.push(other),
        }
    }

    let normalized = parts.join("/");
    if trailing_slash {
        Ok(format!("{normalized}/"))
    } else {
        Ok(normalized)
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A fresh directory removed when the test ends.
    pub(crate) struct TempDirectory(PathBuf);

    impl TempDirectory {
        pub(crate) fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "leaf-backup-store-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("creating the test directory");
            Self(path)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup_store::test_support::TempDirectory;
    use crate::backups::STORE_NODE_LOCAL;

    struct FakeStore;

    #[async_trait]
    impl BackupStoreAdapter for FakeStore {
        async fn put(&self, _location: &str, _bytes: &[u8]) -> Result<(), DomainError> {
            Ok(())
        }

        async fn get(&self, _location: &str) -> Result<Vec<u8>, DomainError> {
            Ok(Vec::new())
        }

        async fn delete(&self, _location: &str) -> Result<(), DomainError> {
            Ok(())
        }

        async fn list(&self, _prefix: &str) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn locations_are_normalized_and_confined() {
        assert_eq!(
            parse_location("/backups/one.tar.gz").expect("a leading slash is confined"),
            "backups/one.tar.gz"
        );
        assert!(parse_location("../escape.tar.gz").is_err());
        assert!(parse_location("backups/").is_err());
        assert_eq!(
            parse_prefix("backups/").expect("a trailing slash prefix"),
            "backups/"
        );
        assert_eq!(parse_prefix("").expect("an empty prefix"), "");
        assert!(parse_prefix("../escape").is_err());
    }

    #[test]
    fn the_registry_refuses_unknown_and_duplicate_schemas() {
        let mut stores = BackupStores::new();
        let unknown = BackupStore::new("custom", BTreeMap::new(), "").expect("a store");
        let error = stores.open(&unknown).err().expect("an unknown schema");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");

        let error = stores
            .register("  ", |_| Err(DomainError::unsupported("unused")))
            .expect_err("a blank schema");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");

        let error = stores
            .register(STORE_NODE_LOCAL, |_| {
                Err(DomainError::unsupported("unused"))
            })
            .expect_err("a duplicate schema");
        assert!(matches!(error, DomainError::Conflict(_)), "{error}");

        stores
            .register("custom", |_| {
                Ok(Arc::new(FakeStore) as Arc<dyn BackupStoreAdapter>)
            })
            .expect("registering an extension adapter");
        assert!(stores.open(&unknown).is_ok());
    }

    #[tokio::test]
    async fn the_registry_selects_the_node_local_adapter() {
        let temp = TempDirectory::new("registry");
        let directory = temp.path().join("local");
        let configuration = BTreeMap::from([(
            NODE_LOCAL_DIRECTORY.to_owned(),
            directory.to_string_lossy().into_owned(),
        )]);
        let store = BackupStore::new(STORE_NODE_LOCAL, configuration, "").expect("a store");
        let adapter = BackupStores::new().open(&store).expect("the adapter");

        adapter
            .put("backups/one.tar.gz", b"local")
            .await
            .expect("storing an archive");
        assert_eq!(
            adapter
                .get("backups/one.tar.gz")
                .await
                .expect("reading the archive"),
            b"local"
        );
    }
}
