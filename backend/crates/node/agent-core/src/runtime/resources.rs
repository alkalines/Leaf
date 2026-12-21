//! Media, storage, and lifecycle operations.
//!
//! Node-level operations aggregate or pick the first provider that declares
//! the capability. Instance-addressed operations resolve the provider serving
//! the reference's kind and check that it owns the id before requiring the
//! capability.

use leaf_kernel::error::DomainError;

use crate::lifecycle::{
    CloneRequest, InstanceConfiguration, LifecycleProvider, MigrateDiskRequest, MigrateRequest,
    RebuildRequest, ResizeRequest,
};
use crate::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider, OsImage};
use crate::provider::{ExternalId, ProgressSink};
use crate::runtime::{InstanceRef, NodeRuntime};
use crate::storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, VolumeInfo,
};

/// Media, storage, and lifecycle operations.
pub struct Resources {
    runtime: NodeRuntime,
}

impl Resources {
    pub(crate) fn new(runtime: NodeRuntime) -> Self {
        Self { runtime }
    }

    // --- Media --------------------------------------------------------------

    /// List templates or ISOs across every media provider.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure.
    pub async fn list_media(&self, kind: MediaKind) -> Result<Vec<MediaEntry>, DomainError> {
        let mut entries = Vec::new();
        for provider in self.runtime.registry().media_providers() {
            entries.extend(provider.list_media(kind).await?);
        }
        Ok(entries)
    }

    /// List the curated OS images the node's providers publish.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves OS images,
    /// or the provider's failure.
    pub async fn list_os_images(&self) -> Result<Vec<OsImage>, DomainError> {
        let providers = self.runtime.registry().os_image_providers();
        if providers.is_empty() {
            return Err(DomainError::unsupported("os images"));
        }

        let mut images = Vec::new();
        for provider in providers {
            images.extend(provider.list_os_images().await?);
        }
        Ok(images)
    }

    /// Download a template or ISO, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves media, or
    /// the provider's failure.
    pub async fn download_media(
        &self,
        request: MediaDownload,
        progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let provider = self.first_media_provider()?;
        provider.download_media(request, progress).await
    }

    /// Delete a template or ISO.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves media, or
    /// the provider's failure.
    pub async fn delete_media(&self, kind: MediaKind, id: &ExternalId) -> Result<(), DomainError> {
        let provider = self.first_media_provider()?;
        provider.delete_media(kind, id).await
    }

    /// Capture an instance's disks as a template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks media support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn create_template(
        &self,
        instance: InstanceRef,
        name: &str,
        description: &str,
        progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.media()?;
        provider
            .create_template(instance.id(), name, description, progress)
            .await
    }

    /// Attach an ISO to a CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks media support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn attach_iso(
        &self,
        instance: InstanceRef,
        iso_id: &ExternalId,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.media()?;
        provider.attach_iso(instance.id(), iso_id, slot, boot).await
    }

    /// Detach the ISO from a CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks media support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn detach_iso(&self, instance: InstanceRef, slot: &str) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.media()?;
        provider.detach_iso(instance.id(), slot).await
    }

    fn first_media_provider(&self) -> Result<std::sync::Arc<dyn MediaProvider>, DomainError> {
        self.runtime
            .registry()
            .media_providers()
            .into_iter()
            .next()
            .ok_or_else(|| DomainError::unsupported("media"))
    }

    // --- Storage ------------------------------------------------------------

    /// List the node's storage pools across every storage provider.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure.
    pub async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        let mut pools = Vec::new();
        for provider in self.runtime.registry().storage_providers() {
            pools.extend(provider.list_pools().await?);
        }
        Ok(pools)
    }

    /// Create a volume in a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves storage,
    /// or the provider's failure.
    pub async fn create_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let provider = self.first_storage_provider()?;
        provider.create_volume(pool, name, size_gb).await
    }

    /// Delete a volume from a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves storage,
    /// or the provider's failure.
    pub async fn delete_volume(&self, pool: &str, name: &str) -> Result<(), DomainError> {
        let provider = self.first_storage_provider()?;
        provider.delete_volume(pool, name).await
    }

    /// Grow a volume to `size_gb`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves storage,
    /// or the provider's failure.
    pub async fn resize_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let provider = self.first_storage_provider()?;
        provider.resize_volume(pool, name, size_gb).await
    }

    /// Grow an instance's disk after checking local ownership.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks storage support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn resize_disk(
        &self,
        instance: InstanceRef,
        disk: &str,
        size_gb: u64,
        resize_filesystem: bool,
    ) -> Result<DiskResizeResult, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.storage()?;
        provider
            .resize_disk(instance.id(), disk, size_gb, resize_filesystem)
            .await
    }

    /// List disks the node holds that no server owns.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure.
    pub async fn list_orphaned_disks(&self) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        let mut disks = Vec::new();
        for provider in self.runtime.registry().storage_providers() {
            disks.extend(provider.list_orphaned_disks().await?);
        }
        Ok(disks)
    }

    /// Remove an orphaned disk.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves storage,
    /// or the provider's failure.
    pub async fn remove_orphaned_disk(&self, id: &ExternalId) -> Result<(), DomainError> {
        let provider = self.first_storage_provider()?;
        provider.remove_orphaned_disk(id).await
    }

    /// Report SMART health across the storage providers.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure.
    pub async fn list_smart(&self) -> Result<Vec<SmartDiskInfo>, DomainError> {
        let mut disks = Vec::new();
        for provider in self.runtime.registry().storage_providers() {
            disks.extend(provider.list_smart().await?);
        }
        Ok(disks)
    }

    /// Report the node's RAID arrays across the storage providers.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure.
    pub async fn list_raid(&self) -> Result<Vec<RaidArrayInfo>, DomainError> {
        let mut arrays = Vec::new();
        for provider in self.runtime.registry().storage_providers() {
            arrays.extend(provider.list_raid().await?);
        }
        Ok(arrays)
    }

    fn first_storage_provider(
        &self,
    ) -> Result<std::sync::Arc<dyn crate::storage::StorageProvider>, DomainError> {
        self.runtime
            .registry()
            .storage_providers()
            .into_iter()
            .next()
            .ok_or_else(|| DomainError::unsupported("storage"))
    }

    // --- Lifecycle ----------------------------------------------------------

    /// Reinstall an instance from a template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn rebuild(
        &self,
        instance: InstanceRef,
        request: RebuildRequest,
        progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.rebuild(instance.id(), request, progress).await
    }

    /// Clone an instance into a new one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn clone(
        &self,
        instance: InstanceRef,
        request: CloneRequest,
        progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        LifecycleProvider::clone(provider.as_ref(), instance.id(), request, progress).await
    }

    /// Boot the rescue image with a password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn rescue(&self, instance: InstanceRef, password: &str) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.rescue(instance.id(), password).await
    }

    /// Disable rescue mode and restore normal boot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn disable_rescue(&self, instance: InstanceRef) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.disable_rescue(instance.id()).await
    }

    /// Resize an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn resize(
        &self,
        instance: InstanceRef,
        request: ResizeRequest,
        progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.resize(instance.id(), request, progress).await
    }

    /// Migrate an instance to another node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn migrate(
        &self,
        instance: InstanceRef,
        request: MigrateRequest,
        progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.migrate(instance.id(), request, progress).await
    }

    /// Move an instance's disk to another pool on the same node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn migrate_disk(
        &self,
        instance: InstanceRef,
        request: MigrateDiskRequest,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.migrate_disk(instance.id(), request).await
    }

    /// Cancel an in-progress transfer and discard its staged data.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn cancel_transfer(&self, instance: InstanceRef) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.cancel_transfer(instance.id()).await
    }

    /// Change the guest hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn set_hostname(
        &self,
        instance: InstanceRef,
        hostname: &str,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.set_hostname(instance.id(), hostname).await
    }

    /// Change the root password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn set_root_password(
        &self,
        instance: InstanceRef,
        password: &str,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.set_root_password(instance.id(), password).await
    }

    /// Replace the instance's full configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn update_config(
        &self,
        instance: InstanceRef,
        config: InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.update_config(instance.id(), config).await
    }

    /// Run the instance's install script.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn run_install_script(
        &self,
        instance: InstanceRef,
        progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.run_install_script(instance.id(), progress).await
    }

    /// Push a suspension state change to the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn set_suspended(
        &self,
        instance: InstanceRef,
        suspended: bool,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.set_suspended(instance.id(), suspended).await
    }

    /// Read the latest install output for the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn install_logs(&self, instance: InstanceRef) -> Result<String, DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.install_logs(instance.id()).await
    }

    /// Restore an instance from a backup archive on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves the kind or
    /// it lacks lifecycle support, [`DomainError::NotFound`] when the kind's
    /// provider does not own the id, or the provider's failure.
    pub async fn restore_backup(
        &self,
        instance: InstanceRef,
        archive: &str,
    ) -> Result<(), DomainError> {
        let entry = self.runtime.resolve(&instance).await?;
        let provider = entry.lifecycle()?;
        provider.restore_backup(instance.id(), archive).await
    }
}
