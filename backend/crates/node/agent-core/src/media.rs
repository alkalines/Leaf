//! Media operations: templates, ISOs, downloads, OS image catalogs, and
//! CD-ROM attachment.
//!
//! Providers that do not serve media inherit the default methods, which answer
//! with [`DomainError::Unsupported`] so the panel can surface a `422` naming the
//! operation instead of guessing.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::kind::InstanceKind;
use crate::provider::{ExternalId, ProgressSink};

/// Which kind of media record an operation addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// An OS template.
    Template,
    /// An ISO image.
    Iso,
}

impl MediaKind {
    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Template => "template",
            Self::Iso => "iso",
        }
    }
}

/// One template or ISO a node reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEntry {
    /// The provider's identifier for the media.
    pub id: ExternalId,
    /// The display name.
    pub name: String,
    /// Template or ISO.
    pub kind: MediaKind,
    /// Whether the node holds a ready copy.
    pub available: bool,
    /// Size in bytes, when known.
    pub size_bytes: u64,
}

/// One operating system image from a curated catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsImage {
    /// The canonical alias used to reference the image.
    pub alias: String,
    /// The distribution name.
    pub distribution: String,
    /// The distribution release.
    pub release: String,
    /// The image variant (for example `default` or `cloud`).
    pub variant: String,
    /// The architecture the image targets.
    pub architecture: String,
    /// Whether the image can back a virtual machine.
    pub vm: bool,
    /// Whether the image can back a container.
    pub container: bool,
}

/// A download request for one media item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDownload {
    /// Template or ISO.
    pub kind: MediaKind,
    /// The media identifier the panel knows.
    pub id: ExternalId,
    /// The display name.
    pub name: String,
    /// The URL or path to fetch from.
    pub source: String,
    /// Where the source comes from: `url`, `file`, or `incus`.
    pub source_kind: String,
    /// The instance kind the media must back, when the source serves more than
    /// one (an Incus alias can publish both a container and a VM image).
    pub instance_kind: Option<InstanceKind>,
}

/// Media operations a provider may serve.
#[async_trait]
pub trait MediaProvider: Send + Sync {
    /// Whether this provider serves media operations.
    fn supports_media(&self) -> bool {
        false
    }

    /// List templates or ISOs the node knows about.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// media, or the provider's own failure.
    async fn list_media(&self, _kind: MediaKind) -> Result<Vec<MediaEntry>, DomainError> {
        Err(DomainError::unsupported("media list"))
    }

    /// Whether this provider serves a curated OS image catalog.
    fn supports_os_images(&self) -> bool {
        false
    }

    /// List the OS images available for this node's architecture.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve OS
    /// images, or the provider's own failure.
    async fn list_os_images(&self) -> Result<Vec<OsImage>, DomainError> {
        Err(DomainError::unsupported("os images"))
    }

    /// Download a template or ISO, reporting progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// media, or the provider's own failure.
    async fn download_media(
        &self,
        _request: MediaDownload,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("media download"))
    }

    /// Delete a template or ISO from the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// media, or the provider's own failure.
    async fn delete_media(&self, _kind: MediaKind, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("media delete"))
    }

    /// Capture an instance's disks as a new template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// templates, or the provider's own failure.
    async fn create_template(
        &self,
        _id: &ExternalId,
        _name: &str,
        _description: &str,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("template creation"))
    }

    /// Attach an ISO to a CD-ROM slot, optionally making it the boot device.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// ISOs, or the provider's own failure.
    async fn attach_iso(
        &self,
        _id: &ExternalId,
        _iso_id: &ExternalId,
        _slot: &str,
        _boot: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("iso attach"))
    }

    /// Detach the ISO from a CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// ISOs, or the provider's own failure.
    async fn detach_iso(&self, _id: &ExternalId, _slot: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("iso detach"))
    }
}

/// Run the [`MediaProvider`] contract against one implementation.
///
/// A provider that declares support must list, download and delete media; one
/// that does not must answer every operation with [`DomainError::Unsupported`].
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_media_contract(build: impl Fn() -> Arc<dyn MediaProvider>) {
    let provider = build();

    if !provider.supports_media() {
        let error = provider
            .list_media(MediaKind::Template)
            .await
            .expect_err("an unsupported provider refuses media operations");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");

        let error = provider
            .delete_media(MediaKind::Iso, &ExternalId::new("missing"))
            .await
            .expect_err("an unsupported provider refuses deletes");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");

        return;
    }

    let entries = provider
        .list_media(MediaKind::Template)
        .await
        .expect("a supporting provider lists templates");
    for entry in &entries {
        assert_eq!(entry.kind, MediaKind::Template);
        assert_ne!(entry.name, "");
    }

    let id = ExternalId::new("contract-media");
    let progress = Box::new(crate::provider::RecordingSink::default());
    let created = provider
        .download_media(
            MediaDownload {
                kind: MediaKind::Iso,
                id: id.clone(),
                name: "contract.iso".to_owned(),
                source: "https://example.invalid/contract.iso".to_owned(),
                source_kind: "url".to_owned(),
                instance_kind: None,
            },
            progress,
        )
        .await
        .expect("a supporting provider downloads media");
    assert_ne!(created.as_str(), "");

    provider
        .delete_media(MediaKind::Iso, &created)
        .await
        .expect("a supporting provider deletes what it downloaded");
}
