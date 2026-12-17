//! Passthrough devices: USB and PCI (GPU) devices attached to VMs.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::ExternalId;

/// The passthrough kind a device belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassthroughKind {
    /// A PCI device, typically a GPU.
    Pci,
    /// A USB device.
    Usb,
}

impl PassthroughKind {
    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pci => "pci",
            Self::Usb => "usb",
        }
    }
}

/// One passthrough-capable device a node reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassthroughDeviceInfo {
    /// The node's identifier for the device.
    pub id: ExternalId,
    /// The display name.
    pub name: String,
    /// PCI or USB.
    pub kind: PassthroughKind,
    /// The vendor identifier.
    pub vendor: String,
    /// The product identifier.
    pub product: String,
    /// The instance the device is assigned to, when assigned.
    pub assigned_to: Option<ExternalId>,
}

/// Passthrough operations a provider may serve.
#[async_trait]
pub trait PassthroughProvider: Send + Sync {
    /// Whether this provider serves passthrough devices.
    fn supports_passthrough(&self) -> bool {
        false
    }

    /// List the passthrough-capable devices the node reports.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// passthrough, or the provider's own failure.
    async fn list_passthrough_devices(&self) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        Err(DomainError::unsupported("passthrough devices"))
    }

    /// Attach a device to an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// passthrough, or the provider's own failure.
    async fn attach_passthrough_device(
        &self,
        _id: &ExternalId,
        _device_id: &ExternalId,
        _kind: PassthroughKind,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough attach"))
    }

    /// Detach a device from an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// passthrough, or the provider's own failure.
    async fn detach_passthrough_device(
        &self,
        _id: &ExternalId,
        _device_id: &ExternalId,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough detach"))
    }
}

/// Run the [`PassthroughProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_passthrough_contract(build: impl Fn() -> Arc<dyn PassthroughProvider>) {
    let provider = build();

    if !provider.supports_passthrough() {
        let error = provider
            .list_passthrough_devices()
            .await
            .expect_err("an unsupported provider refuses passthrough listing");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }
}
