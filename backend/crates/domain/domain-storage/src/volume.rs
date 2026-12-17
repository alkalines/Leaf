//! Block volumes attached to servers independently of the root disk.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::ids::{PoolId, VolumeId};

/// The maximum number of extra volumes one server may hold.
pub const MAX_VOLUMES_PER_SERVER: usize = 8;

/// A block volume stored in a pool and optionally attached to a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    id: VolumeId,
    name: String,
    size_gb: u64,
    pool_id: PoolId,
    server_id: Option<ServerId>,
    format: String,
}

impl Volume {
    /// Create an unattached volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or the size is
    /// zero.
    pub fn new(
        id: VolumeId,
        name: String,
        size_gb: u64,
        pool_id: PoolId,
        format: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if size_gb == 0 {
            return Err(DomainError::validation("size_gb", "must be positive"));
        }

        Ok(Self {
            id,
            name,
            size_gb,
            pool_id,
            server_id: None,
            format,
        })
    }

    /// The volume identifier.
    #[must_use]
    pub fn id(&self) -> VolumeId {
        self.id
    }

    /// The volume name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The size in gigabytes.
    #[must_use]
    pub fn size_gb(&self) -> u64 {
        self.size_gb
    }

    /// The pool holding the volume.
    #[must_use]
    pub fn pool_id(&self) -> PoolId {
        self.pool_id
    }

    /// The server holding the volume, if any.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The on-disk format.
    #[must_use]
    pub fn format(&self) -> &str {
        &self.format
    }

    /// Whether the volume is attached to a server.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.server_id.is_some()
    }

    /// Attach the volume to a server.
    ///
    /// Refused when the volume already belongs to another server or the server
    /// already holds the maximum number of volumes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] on either refusal.
    pub fn attach(
        &mut self,
        server_id: ServerId,
        server_volume_count: usize,
    ) -> Result<(), DomainError> {
        if let Some(current) = self.server_id {
            if current == server_id {
                return Ok(());
            }
            return Err(DomainError::conflict(
                "the volume is attached to another server",
            ));
        }
        if server_volume_count >= MAX_VOLUMES_PER_SERVER {
            return Err(DomainError::conflict(
                "the server already holds the maximum number of volumes",
            ));
        }

        self.server_id = Some(server_id);
        Ok(())
    }

    /// Detach the volume.
    ///
    /// Refused while the server is running unless the node supports hot-unplug.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when detached is impossible now.
    pub fn detach(
        &mut self,
        server_running: bool,
        hot_unplug_supported: bool,
    ) -> Result<(), DomainError> {
        if !self.is_attached() {
            return Err(DomainError::conflict("the volume is not attached"));
        }
        if server_running && !hot_unplug_supported {
            return Err(DomainError::conflict(
                "the server is running and the node does not support hot-unplug",
            ));
        }

        self.server_id = None;
        Ok(())
    }

    /// Grow the volume; shrinking is rejected.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the new size is not larger.
    pub fn resize(&mut self, new_size_gb: u64) -> Result<(), DomainError> {
        if new_size_gb <= self.size_gb {
            return Err(DomainError::validation(
                "size_gb",
                "shrinking a volume is not allowed",
            ));
        }

        self.size_gb = new_size_gb;
        Ok(())
    }

    /// Refuse deleting an attached volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when attached.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if self.is_attached() {
            return Err(DomainError::conflict(
                "an attached volume cannot be deleted",
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume() -> Volume {
        Volume::new(
            VolumeId::new(),
            "data".to_owned(),
            10,
            PoolId::new(),
            "qcow2".to_owned(),
        )
        .expect("valid volume")
    }

    #[test]
    fn attach_and_detach_round_trip() {
        let mut volume = volume();
        let server = ServerId::new();

        volume.attach(server, 0).expect("attach");
        assert_eq!(volume.server_id(), Some(server));
        volume.detach(false, false).expect("detach stopped server");
        assert!(!volume.is_attached());
    }

    #[test]
    fn attach_to_another_server_is_refused() {
        let mut volume = volume();
        volume.attach(ServerId::new(), 0).expect("attach");

        let error = volume
            .attach(ServerId::new(), 0)
            .expect_err("owned by another server");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn attach_respects_the_volume_limit() {
        let mut volume = volume();
        let error = volume
            .attach(ServerId::new(), MAX_VOLUMES_PER_SERVER)
            .expect_err("at the limit");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn detach_on_running_server_without_hot_unplug_is_refused() {
        let mut volume = volume();
        volume.attach(ServerId::new(), 0).expect("attach");

        let error = volume.detach(true, false).expect_err("no hot-unplug");
        assert!(matches!(error, DomainError::Conflict(_)));
        volume.detach(true, true).expect("hot-unplug supported");
    }

    #[test]
    fn resize_grows_and_rejects_shrinking() {
        let mut volume = volume();
        volume.resize(20).expect("grow");
        assert_eq!(volume.size_gb(), 20);

        let error = volume.resize(10).expect_err("shrink");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "size_gb"));
        let error = volume.resize(20).expect_err("same size is not growth");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "size_gb"));
    }

    #[test]
    fn attached_volume_cannot_be_deleted() {
        let mut volume = volume();
        volume.attach(ServerId::new(), 0).expect("attach");

        let error = volume.ensure_deletable().expect_err("attached");
        assert!(matches!(error, DomainError::Conflict(_)));

        volume.detach(false, false).expect("detach");
        volume.ensure_deletable().expect("detached");
    }

    #[test]
    fn zero_size_and_blank_name_are_rejected() {
        assert!(
            Volume::new(
                VolumeId::new(),
                "data".to_owned(),
                0,
                PoolId::new(),
                "qcow2".to_owned(),
            )
            .is_err()
        );
        assert!(
            Volume::new(
                VolumeId::new(),
                " ".to_owned(),
                10,
                PoolId::new(),
                "qcow2".to_owned(),
            )
            .is_err()
        );
    }
}
