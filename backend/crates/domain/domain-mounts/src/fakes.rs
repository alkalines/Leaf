//! In-memory double for the mount repository port, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::mount::{Mount, MountId};
use crate::ports::MountRepository;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`MountRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryMountRepository {
    mounts: Mutex<Vec<Mount>>,
}

#[async_trait]
impl MountRepository for InMemoryMountRepository {
    async fn create(&self, mount: &Mount) -> Result<(), DomainError> {
        let mut mounts = lock(&self.mounts);
        if mounts
            .iter()
            .any(|stored| stored.id() == mount.id() || stored.name() == mount.name())
        {
            return Err(DomainError::conflict("mount already exists"));
        }
        mounts.push(mount.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: MountId) -> Result<Option<Mount>, DomainError> {
        Ok(lock(&self.mounts)
            .iter()
            .find(|mount| mount.id() == id)
            .cloned())
    }

    async fn update(&self, mount: &Mount) -> Result<(), DomainError> {
        let mut mounts = lock(&self.mounts);
        if mounts
            .iter()
            .any(|stored| stored.id() != mount.id() && stored.name() == mount.name())
        {
            return Err(DomainError::conflict("mount already exists"));
        }
        let stored = mounts
            .iter_mut()
            .find(|stored| stored.id() == mount.id())
            .ok_or_else(|| DomainError::not_found("mount"))?;
        *stored = mount.clone();
        Ok(())
    }

    async fn delete(&self, id: MountId) -> Result<(), DomainError> {
        lock(&self.mounts).retain(|mount| mount.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Mount>, DomainError> {
        Ok(lock(&self.mounts).clone())
    }
}
