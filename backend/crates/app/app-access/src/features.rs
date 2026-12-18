//! Client-facing feature flags that gate optional server features.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// Feature flags the panel applies to client operations.
///
/// The defaults match the reference panel: client database management is on,
/// client allocation creation is off until an administrator enables it, and
/// client database creation may pick a random host and generate a missing
/// name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientFeatures {
    allocations_enabled: bool,
    databases_enabled: bool,
    databases_allow_random: bool,
}

impl Default for ClientFeatures {
    fn default() -> Self {
        Self {
            allocations_enabled: false,
            databases_enabled: true,
            databases_allow_random: true,
        }
    }
}

impl ClientFeatures {
    /// Build the flags explicitly, allowing random database host selection.
    #[must_use]
    pub fn new(allocations_enabled: bool, databases_enabled: bool) -> Self {
        Self {
            allocations_enabled,
            databases_enabled,
            databases_allow_random: true,
        }
    }

    /// Override whether clients may add allocations to their servers.
    #[must_use]
    pub fn with_allocations_enabled(mut self, enabled: bool) -> Self {
        self.allocations_enabled = enabled;
        self
    }

    /// Override whether clients may manage server databases.
    #[must_use]
    pub fn with_databases_enabled(mut self, enabled: bool) -> Self {
        self.databases_enabled = enabled;
        self
    }

    /// Override whether client database creation may choose a random host and
    /// generate a missing name.
    #[must_use]
    pub fn with_databases_allow_random(mut self, allow: bool) -> Self {
        self.databases_allow_random = allow;
        self
    }

    /// Whether clients may add allocations to their servers.
    #[must_use]
    pub fn allocations_enabled(&self) -> bool {
        self.allocations_enabled
    }

    /// Whether clients may manage server databases.
    #[must_use]
    pub fn databases_enabled(&self) -> bool {
        self.databases_enabled
    }

    /// Whether client database creation may choose a random linked or global
    /// host and generate a missing name.
    #[must_use]
    pub fn databases_allow_random(&self) -> bool {
        self.databases_allow_random
    }

    /// Refuse a client allocation operation while the flag is off.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when client allocation creation is
    /// disabled.
    pub fn require_allocations(&self) -> Result<(), DomainError> {
        if self.allocations_enabled {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// Refuse a client database operation while the flag is off.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when client databases are disabled.
    pub fn require_databases(&self) -> Result<(), DomainError> {
        if self.databases_enabled {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_reference_panel() {
        let features = ClientFeatures::default();

        assert!(!features.allocations_enabled());
        assert!(features.databases_enabled());
        assert!(features.databases_allow_random());
        assert_eq!(features.require_allocations(), Err(DomainError::Forbidden));
        assert_eq!(features.require_databases(), Ok(()));
    }

    #[test]
    fn disabled_client_databases_refuse_database_operations() {
        let features = ClientFeatures::new(false, false);

        assert_eq!(features.require_databases(), Err(DomainError::Forbidden));
        assert_eq!(features.require_allocations(), Err(DomainError::Forbidden));
    }

    #[test]
    fn enabled_flags_allow_the_operations() {
        let features = ClientFeatures::new(true, true);

        assert_eq!(features.require_allocations(), Ok(()));
        assert_eq!(features.require_databases(), Ok(()));
    }

    #[test]
    fn random_database_host_selection_is_on_by_default_and_can_be_turned_off() {
        assert!(ClientFeatures::new(true, true).databases_allow_random());

        let features = ClientFeatures::default().with_databases_allow_random(false);
        assert!(!features.databases_allow_random());
        assert!(features.databases_enabled());
    }
}
