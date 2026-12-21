//! Lifecycle operations on an existing instance: rebuild, clone, rescue,
//! resize, migrate, disk migration, hostname and root password.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::{ExternalId, ProgressSink};

/// A rebuild request: reinstall the OS from a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuildRequest {
    /// The template or image to reinstall from.
    pub template: String,
    /// The new root password.
    pub root_password: String,
    /// An optional hostname to set during the reinstall.
    pub hostname: Option<String>,
}

/// A clone request: copy an instance into a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneRequest {
    /// The name of the new instance.
    pub name: String,
    /// Whether to take an internal snapshot for a live clone.
    pub snapshot: bool,
    /// Whether to copy the disks.
    pub include_disks: bool,
    /// An optional destination node.
    pub target_node: Option<String>,
}

/// A resize request: new resources, live when supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeRequest {
    /// New CPU cores.
    pub cores: u32,
    /// New memory in megabytes.
    pub memory_mb: u64,
    /// New disk in gigabytes.
    pub disk_gb: u64,
    /// Whether the provider must apply the change while running.
    pub live: bool,
}

/// A migration request: move an instance to another node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateRequest {
    /// The destination node.
    pub target_node: String,
    /// Whether the instance stays running across the move.
    pub live: bool,
    /// Whether only the disks move.
    pub disk_only: bool,
    /// An optional destination storage pool.
    pub pool: Option<String>,
    /// An optional target disk format (`qcow2`, ...).
    pub format: Option<String>,
}

/// A disk migration request on the same node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateDiskRequest {
    /// The source pool.
    pub from_pool: String,
    /// The destination pool.
    pub to_pool: String,
    /// An optional target disk format.
    pub format: Option<String>,
}

/// One allocation as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceAllocation {
    /// The allocation id.
    pub id: String,
    /// The bound IP address.
    pub ip: String,
    /// The bound port.
    pub port: u16,
    /// Whether this is the primary allocation.
    pub primary: bool,
}

/// One mount as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceMount {
    /// The path on the node.
    pub source: String,
    /// The path inside the instance.
    pub target: String,
    /// Whether the instance mounts it read-only.
    pub read_only: bool,
}

/// The full configuration of an instance on its node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceConfiguration {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image the instance runs.
    pub image: String,
    /// Environment variables, including the panel's `SERVER_*` values.
    pub environment: BTreeMap<String, String>,
    /// The startup command with placeholders resolved.
    pub startup: String,
    /// The allocations bound to the instance.
    pub allocations: Vec<InstanceAllocation>,
    /// The mounts that apply to the instance.
    pub mounts: Vec<InstanceMount>,
    /// The egg's process configuration as a JSON document.
    pub process_configuration: String,
    /// Provider-specific settings, matching the extras sent at creation.
    pub extras: BTreeMap<String, String>,
}

/// Lifecycle operations a provider may serve.
#[async_trait]
pub trait LifecycleProvider: Send + Sync {
    /// Whether this provider serves lifecycle operations.
    fn supports_lifecycle(&self) -> bool {
        false
    }

    /// Reinstall the OS from a template, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// lifecycle operations, or the provider's own failure.
    async fn rebuild(
        &self,
        _id: &ExternalId,
        _request: RebuildRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rebuild"))
    }

    /// Clone an instance into a new one, reporting progress and the new id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// lifecycle operations, or the provider's own failure.
    async fn clone(
        &self,
        _id: &ExternalId,
        _request: CloneRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("clone"))
    }

    /// Boot the rescue image with a password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// rescue mode, or the provider's own failure.
    async fn rescue(&self, _id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue"))
    }

    /// Disable rescue mode and restore normal boot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// rescue mode, or the provider's own failure.
    async fn disable_rescue(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue disable"))
    }

    /// Resize the instance, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// resize, or the provider's own failure.
    async fn resize(
        &self,
        _id: &ExternalId,
        _request: ResizeRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("resize"))
    }

    /// Migrate the instance to another node, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// migration, or the provider's own failure.
    async fn migrate(
        &self,
        _id: &ExternalId,
        _request: MigrateRequest,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("migrate"))
    }

    /// Move the instance's disk to another pool on the same node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// disk migration, or the provider's own failure.
    async fn migrate_disk(
        &self,
        _id: &ExternalId,
        _request: MigrateDiskRequest,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("disk migrate"))
    }

    /// Cancel an in-progress transfer and discard its staged data.
    ///
    /// # Errors
    ///
    /// Returns the provider's own failure.
    async fn cancel_transfer(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Ok(())
    }

    /// Change the guest hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// hostname changes, or the provider's own failure.
    async fn set_hostname(&self, _id: &ExternalId, _hostname: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("hostname"))
    }

    /// Change the root password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// root password changes, or the provider's own failure.
    async fn set_root_password(
        &self,
        _id: &ExternalId,
        _password: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("root password"))
    }

    /// Replace the instance's full configuration; applying the same
    /// configuration twice leaves the instance unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// configuration updates, or the provider's own failure.
    async fn update_config(
        &self,
        _id: &ExternalId,
        _config: InstanceConfiguration,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("configuration update"))
    }

    /// Run the instance's install script, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// install scripts, or the provider's own failure.
    async fn run_install_script(
        &self,
        _id: &ExternalId,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("install script"))
    }

    /// Push a suspension state change to the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// suspension, or the provider's own failure.
    async fn set_suspended(&self, _id: &ExternalId, _suspended: bool) -> Result<(), DomainError> {
        Err(DomainError::unsupported("suspension"))
    }

    /// Read the latest install output for the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not keep
    /// install output, or the provider's own failure.
    async fn install_logs(&self, _id: &ExternalId) -> Result<String, DomainError> {
        Err(DomainError::unsupported("install logs"))
    }
    /// Restore an instance from a backup archive on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider cannot restore
    /// archives.
    async fn restore_backup(&self, _id: &ExternalId, _archive: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("restore backup"))
    }
}

/// Run the [`LifecycleProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_lifecycle_contract(build: impl Fn() -> Arc<dyn LifecycleProvider>) {
    let provider = build();

    if !provider.supports_lifecycle() {
        let error = provider
            .rebuild(
                &ExternalId::new("missing"),
                RebuildRequest {
                    template: "alpine".to_owned(),
                    root_password: "secret".to_owned(),
                    hostname: None,
                },
                Box::new(crate::provider::RecordingSink::default()),
            )
            .await
            .expect_err("an unsupported provider refuses rebuild");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");

        let error = provider
            .resize(
                &ExternalId::new("missing"),
                ResizeRequest {
                    cores: 2,
                    memory_mb: 1024,
                    disk_gb: 20,
                    live: true,
                },
                Box::new(crate::provider::RecordingSink::default()),
            )
            .await
            .expect_err("an unsupported provider refuses resize");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }
}
