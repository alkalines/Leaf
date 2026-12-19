//! The resources a server is created with.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The resource spec of a server instance.
///
/// Built through [`ServerSpec::builder`] because most fields are optional while
/// a caller fills them in; the builder validates once, at [`ServerSpecBuilder::build`],
/// so a constructed spec always holds positive values and a non-blank image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSpec {
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    image: String,
}

impl ServerSpec {
    /// Start building a spec.
    #[must_use]
    pub fn builder() -> ServerSpecBuilder {
        ServerSpecBuilder::default()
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

    /// The image the instance is created from.
    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    /// Replace the image, rejecting a blank value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the image is blank.
    pub fn set_image(&mut self, image: impl Into<String>) -> Result<(), DomainError> {
        let image = image.into();
        if image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }
        self.image = image;
        Ok(())
    }
}

/// Fills a [`ServerSpec`] and validates it once.
#[derive(Debug, Default)]
pub struct ServerSpecBuilder {
    cores: Option<u32>,
    memory_mb: Option<u64>,
    disk_gb: Option<u64>,
    image: Option<String>,
}

impl ServerSpecBuilder {
    /// Set the virtual CPU cores.
    #[must_use]
    pub fn cores(mut self, cores: u32) -> Self {
        self.cores = Some(cores);
        self
    }

    /// Set the memory, in megabytes.
    #[must_use]
    pub fn memory_mb(mut self, memory_mb: u64) -> Self {
        self.memory_mb = Some(memory_mb);
        self
    }

    /// Set the disk, in gigabytes.
    #[must_use]
    pub fn disk_gb(mut self, disk_gb: u64) -> Self {
        self.disk_gb = Some(disk_gb);
        self
    }

    /// Set the image the instance is created from.
    #[must_use]
    pub fn image(mut self, image: impl Into<String>) -> Self {
        self.image = Some(image.into());
        self
    }

    /// Validate the values and produce the spec.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] naming the first field that is
    /// missing, non-positive, or blank.
    pub fn build(self) -> Result<ServerSpec, DomainError> {
        let cores = self
            .cores
            .ok_or_else(|| DomainError::validation("cores", "missing"))?;

        if cores == 0 {
            return Err(DomainError::validation("cores", "must be positive"));
        }

        let memory_mb = self
            .memory_mb
            .ok_or_else(|| DomainError::validation("memory_mb", "missing"))?;

        if memory_mb == 0 {
            return Err(DomainError::validation("memory_mb", "must be positive"));
        }

        let disk_gb = self
            .disk_gb
            .ok_or_else(|| DomainError::validation("disk_gb", "missing"))?;

        if disk_gb == 0 {
            return Err(DomainError::validation("disk_gb", "must be positive"));
        }

        let image = self
            .image
            .ok_or_else(|| DomainError::validation("image", "missing"))?;

        if image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }

        Ok(ServerSpec {
            cores,
            memory_mb,
            disk_gb,
            image,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete() -> ServerSpecBuilder {
        ServerSpec::builder()
            .cores(2)
            .memory_mb(2048)
            .disk_gb(20)
            .image("images:ubuntu/26.04")
    }

    #[test]
    fn builder_produces_a_spec_with_the_given_values() {
        let spec = complete().build().expect("a positive spec");

        assert_eq!(spec.cores(), 2);
        assert_eq!(spec.memory_mb(), 2048);
        assert_eq!(spec.disk_gb(), 20);
        assert_eq!(spec.image(), "images:ubuntu/26.04");
    }

    #[test]
    fn zero_cores_are_rejected() {
        let error = complete()
            .cores(0)
            .build()
            .expect_err("zero cores is not a machine");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "cores"),
            "{error}"
        );
    }

    #[test]
    fn zero_memory_is_rejected() {
        let error = complete()
            .memory_mb(0)
            .build()
            .expect_err("zero memory is not a machine");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "memory_mb"),
            "{error}"
        );
    }

    #[test]
    fn zero_disk_is_rejected() {
        let error = complete()
            .disk_gb(0)
            .build()
            .expect_err("zero disk is not a machine");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "disk_gb"),
            "{error}"
        );
    }

    #[test]
    fn blank_image_is_rejected() {
        let error = complete()
            .image("  ")
            .build()
            .expect_err("a server needs an image");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "image"),
            "{error}"
        );
    }

    #[test]
    fn missing_values_are_rejected() {
        let error = ServerSpec::builder()
            .cores(2)
            .build()
            .expect_err("an incomplete spec");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }
}
