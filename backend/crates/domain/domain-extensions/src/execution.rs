//! Port for running extension-contributed work outside extension loading.

use leaf_kernel::error::DomainError;

/// Runs schedule tasks and background tasks contributed by extensions.
pub trait ExtensionExecutor: Send + Sync {
    /// Run the schedule task `action` with `payload` contributed by
    /// `extension`.
    ///
    /// # Errors
    ///
    /// Returns an error when the extension is missing, disabled, or fails.
    fn execute_task(&self, extension: &str, action: &str, payload: &str)
    -> Result<(), DomainError>;

    /// Run the background task `name` contributed by `extension`.
    ///
    /// # Errors
    ///
    /// Returns an error when the extension is missing, disabled, or fails.
    fn execute_background_task(&self, extension: &str, name: &str) -> Result<(), DomainError>;
}
