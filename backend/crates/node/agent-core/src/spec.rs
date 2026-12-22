//! The resources an instance is created with.

use std::collections::BTreeMap;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::kind::InstanceKind;

/// What a provider is asked to create.
///
/// Provider-specific settings ride in `extras`, so one spec serves the VM,
/// container and game kinds. Construction validates the resources once, so a
/// provider never receives a zero-core or blank-image request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceSpec {
    kind: InstanceKind,
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    image: String,
    extras: BTreeMap<String, String>,
    template_id: Option<String>,
    iso_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pool: Option<String>,
}
impl InstanceSpec {
    /// Validate and build a spec.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a resource is zero or the image
    /// is blank.
    pub fn new(
        kind: InstanceKind,
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        image: impl Into<String>,
        extras: BTreeMap<String, String>,
    ) -> Result<Self, DomainError> {
        let image = image.into();

        if cores == 0 {
            return Err(DomainError::validation("cores", "must be positive"));
        }
        if memory_mb == 0 {
            return Err(DomainError::validation("memory_mb", "must be positive"));
        }
        if disk_gb == 0 {
            return Err(DomainError::validation("disk_gb", "must be positive"));
        }
        if image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }

        Ok(Self {
            kind,
            cores,
            memory_mb,
            disk_gb,
            image,
            extras,
            template_id: None,
            iso_id: None,
            pool: None,
        })
    }

    /// The kind of instance to create.
    #[must_use]
    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// Virtual CPU cores.
    #[must_use]
    pub fn cores(&self) -> u32 {
        self.cores
    }

    /// Memory, in megabytes.
    #[must_use]
    pub fn memory_mb(&self) -> u64 {
        self.memory_mb
    }

    /// Disk, in gigabytes.
    #[must_use]
    pub fn disk_gb(&self) -> u64 {
        self.disk_gb
    }

    /// The image to create the instance from.
    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    /// Provider-specific settings.
    #[must_use]
    pub fn extras(&self) -> &BTreeMap<String, String> {
        &self.extras
    }

    /// The OS template the instance is created from, when one was selected.
    #[must_use]
    pub fn template_id(&self) -> Option<&str> {
        self.template_id.as_deref()
    }

    /// The ISO the instance is created from, when one was selected.
    #[must_use]
    pub fn iso_id(&self) -> Option<&str> {
        self.iso_id.as_deref()
    }

    /// Select the OS template the instance is created from.
    #[must_use]
    pub fn with_template_id(mut self, template_id: impl Into<String>) -> Self {
        self.template_id = Some(template_id.into());
        self
    }

    /// Select the ISO the instance is created from.
    #[must_use]
    pub fn with_iso_id(mut self, iso_id: impl Into<String>) -> Self {
        self.iso_id = Some(iso_id.into());
        self
    }

    /// The Incus pool that holds the instance root disk, when chosen.
    #[must_use]
    pub fn pool(&self) -> Option<&str> {
        self.pool.as_deref()
    }

    /// Select the Incus pool that holds the instance root disk.
    #[must_use]
    pub fn with_pool(mut self, pool: impl Into<String>) -> Self {
        self.pool = Some(pool.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extras() -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    #[test]
    fn a_valid_spec_keeps_what_it_was_built_with() {
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            2,
            4096,
            20,
            "paper",
            [("port".to_owned(), "25565".to_owned())]
                .into_iter()
                .collect(),
        )
        .expect("a valid spec");

        assert_eq!(spec.kind(), InstanceKind::Game);
        assert_eq!(spec.cores(), 2);
        assert_eq!(spec.memory_mb(), 4096);
        assert_eq!(spec.disk_gb(), 20);
        assert_eq!(spec.image(), "paper");
        assert_eq!(spec.extras()["port"], "25565");
    }

    #[test]
    fn zero_cores_are_rejected() {
        let error = InstanceSpec::new(InstanceKind::Vm, 0, 1024, 10, "alpine", extras())
            .expect_err("zero cores");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "cores"),
            "{error}"
        );
    }

    #[test]
    fn a_blank_image_is_rejected() {
        let error = InstanceSpec::new(InstanceKind::Container, 1, 512, 5, "  ", extras())
            .expect_err("blank image");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "image"),
            "{error}"
        );
    }
}
