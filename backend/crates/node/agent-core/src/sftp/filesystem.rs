//! The instance filesystem port behind the node's SFTP endpoint.
//!
//! The endpoint serves an instance's files through this port. Production
//! wiring maps it onto the provider's instance filesystem (Incus, Wings, or
//! the game executor) in a later task; tests use an in-memory fake. Paths
//! travel as [`RootPath`], so every operation is confined to the instance root
//! before the port is called.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;

use crate::files::{FileEntry, RootPath};

/// Operations the SFTP endpoint performs on one instance's filesystem.
#[async_trait]
pub trait SftpFilesystem: Send + Sync {
    /// List one directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the directory is absent and the
    /// provider's failure otherwise.
    async fn list(&self, path: &RootPath) -> Result<Vec<FileEntry>, DomainError>;

    /// Read one file's bytes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the file is absent and the
    /// provider's failure otherwise.
    async fn read(&self, path: &RootPath) -> Result<Vec<u8>, DomainError>;

    /// Write one file's bytes, replacing any existing content.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure when the bytes cannot be written.
    async fn write(&self, path: &RootPath, data: &[u8]) -> Result<(), DomainError>;

    /// Create one directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the entry exists and the
    /// provider's failure otherwise.
    async fn create_directory(&self, path: &RootPath) -> Result<(), DomainError>;

    /// Remove one file or empty directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the entry is absent and the
    /// provider's failure otherwise.
    async fn remove(&self, path: &RootPath) -> Result<(), DomainError>;

    /// Rename or move one entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the source is absent and the
    /// provider's failure otherwise.
    async fn rename(&self, from: &RootPath, to: &RootPath) -> Result<(), DomainError>;
}

/// Opens the filesystem of the instance an SFTP capability names.
#[async_trait]
pub trait SftpFilesystems: Send + Sync {
    /// The filesystem for `instance`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the node hosts no such instance.
    async fn open(&self, instance: &GrantInstance) -> Result<Arc<dyn SftpFilesystem>, DomainError>;
}
