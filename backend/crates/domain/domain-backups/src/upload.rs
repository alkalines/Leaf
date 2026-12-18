//! Pending S3 multipart uploads: the upload id the panel must remember
//! between presigning parts and completing or aborting the upload.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::destination::BackupId;

/// One multipart upload the panel started for a node.
///
/// The panel records it when it presigns the parts and removes it after the
/// node reports completion or failure, so a panel restart between those steps
/// still knows the upload id to complete or abort.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingUpload {
    backup_id: BackupId,
    upload_id: String,
    part_size: u64,
    part_count: u32,
    location: String,
}

impl PendingUpload {
    /// Record a multipart upload for a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the upload id, location, or
    /// part size is invalid.
    pub fn new(
        backup_id: BackupId,
        upload_id: String,
        part_size: u64,
        part_count: u32,
        location: String,
    ) -> Result<Self, DomainError> {
        if upload_id.trim().is_empty() {
            return Err(DomainError::validation("upload_id", "must not be blank"));
        }
        if location.trim().is_empty() {
            return Err(DomainError::validation("location", "must not be blank"));
        }
        if part_size == 0 {
            return Err(DomainError::validation("part_size", "must be positive"));
        }
        if part_count == 0 {
            return Err(DomainError::validation("part_count", "must be positive"));
        }
        Ok(Self {
            backup_id,
            upload_id,
            part_size,
            part_count,
            location,
        })
    }

    /// The backup the upload belongs to.
    #[must_use]
    pub fn backup_id(&self) -> BackupId {
        self.backup_id
    }

    /// The S3 upload identifier.
    #[must_use]
    pub fn upload_id(&self) -> &str {
        &self.upload_id
    }

    /// The size of every part except the last.
    #[must_use]
    pub fn part_size(&self) -> u64 {
        self.part_size
    }

    /// The number of parts in the upload.
    #[must_use]
    pub fn part_count(&self) -> u32 {
        self.part_count
    }

    /// The archive location inside the bucket.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }
}
