//! Bounds applied to archive imports and sandboxed execution.

/// Limits the extension host enforces on untrusted archives and modules.
#[derive(Debug, Clone)]
pub struct HostLimits {
    /// Maximum compressed archive size in bytes.
    pub max_archive_bytes: u64,
    /// Maximum total uncompressed size in bytes.
    pub max_extracted_bytes: u64,
    /// Maximum number of entries in an archive.
    pub max_archive_entries: usize,
    /// Maximum uncompressed-to-compressed size ratio for one entry.
    pub max_compression_ratio: u64,
    /// Maximum readme size read from an installed extension.
    pub max_readme_bytes: usize,
    /// Maximum size of one saved setting value.
    pub max_setting_value_bytes: usize,
    /// Maximum captured stdout or stderr size from one execution.
    pub max_stdout_bytes: usize,
    /// Maximum linear memory size of one sandbox instance.
    pub max_memory_bytes: usize,
    /// Fuel granted to one extension execution.
    pub fuel: u64,
}

impl Default for HostLimits {
    fn default() -> Self {
        Self {
            max_archive_bytes: 16 * 1024 * 1024,
            max_extracted_bytes: 32 * 1024 * 1024,
            max_archive_entries: 256,
            max_compression_ratio: 200,
            max_readme_bytes: 256 * 1024,
            max_setting_value_bytes: 4096,
            max_stdout_bytes: 64 * 1024,
            max_memory_bytes: 64 * 1024 * 1024,
            fuel: 100_000_000,
        }
    }
}
