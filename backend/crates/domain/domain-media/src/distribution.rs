//! OS distributions templates are associated with.

use crate::ids::DistributionId;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::architecture::Architecture;

/// A named OS family and version.
///
/// A distribution referenced by a template cannot be deleted: [`Distribution::ensure_deletable`]
/// is the guard every delete path calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distribution {
    id: DistributionId,
    name: String,
    version: String,
    family: String,
    architecture: Architecture,
}

impl Distribution {
    /// Create a distribution.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name, version, or family is
    /// blank.
    pub fn new(
        id: DistributionId,
        name: String,
        version: String,
        family: String,
        architecture: Architecture,
    ) -> Result<Self, DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("version", &version)?;
        require_non_blank("family", &family)?;

        Ok(Self {
            id,
            name,
            version,
            family,
            architecture,
        })
    }

    /// The distribution identifier.
    #[must_use]
    pub fn id(&self) -> DistributionId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The version string.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The OS family.
    #[must_use]
    pub fn family(&self) -> &str {
        &self.family
    }

    /// The architecture the distribution targets.
    #[must_use]
    pub fn architecture(&self) -> Architecture {
        self.architecture
    }

    /// Refuse deleting the distribution while a template references it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when `referenced_by_template` is true.
    pub fn ensure_deletable(&self, referenced_by_template: bool) -> Result<(), DomainError> {
        if referenced_by_template {
            return Err(DomainError::conflict(
                "the distribution is referenced by a template",
            ));
        }

        Ok(())
    }

    /// Rename or retarget the distribution.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub fn edit(
        &mut self,
        name: String,
        version: String,
        family: String,
        architecture: Architecture,
    ) -> Result<(), DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("version", &version)?;
        require_non_blank("family", &family)?;

        self.name = name;
        self.version = version;
        self.family = family;
        self.architecture = architecture;
        Ok(())
    }
}

/// Shared non-blank check for media fields.
pub(crate) fn require_non_blank(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::validation(field, "blank"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distribution() -> Distribution {
        Distribution::new(
            DistributionId::new(),
            "Ubuntu".to_owned(),
            "26.04".to_owned(),
            "debian".to_owned(),
            Architecture::X86_64,
        )
        .expect("valid distribution")
    }

    #[test]
    fn distribution_carries_its_fields() {
        let distribution = distribution();

        assert_eq!(distribution.name(), "Ubuntu");
        assert_eq!(distribution.version(), "26.04");
        assert_eq!(distribution.family(), "debian");
        assert_eq!(distribution.architecture(), Architecture::X86_64);
    }

    #[test]
    fn blank_fields_are_rejected() {
        let error = Distribution::new(
            DistributionId::new(),
            " ".to_owned(),
            "1".to_owned(),
            "family".to_owned(),
            Architecture::X86_64,
        )
        .expect_err("blank name");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "name"));
    }

    #[test]
    fn a_referenced_distribution_cannot_be_deleted() {
        let distribution = distribution();

        let error = distribution
            .ensure_deletable(true)
            .expect_err("in use by a template");
        assert!(matches!(error, DomainError::Conflict(_)));
        distribution.ensure_deletable(false).expect("unused");
    }
}
