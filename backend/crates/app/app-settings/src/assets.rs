//! Logo and favicon asset validation.

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use leaf_kernel::error::DomainError;

/// Maximum decoded size of an inline (data URL) asset: 512 KiB.
pub const MAX_ASSET_BYTES: usize = 512 * 1024;

/// Maximum length of an asset URL or relative path reference.
const MAX_REFERENCE_CHARS: usize = 2048;

/// The inline data URL forms an administrator may set.
const DATA_URL_PREFIXES: [&str; 3] = [
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "data:image/svg+xml;base64,",
];

/// Validates a logo or favicon reference before it is stored.
#[async_trait]
pub trait AssetValidator: Send + Sync {
    /// Reject an unsupported or oversized asset.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an unsupported type, a malformed
    /// data URL, or an asset over `MAX_ASSET_BYTES`.
    async fn validate(&self, field: &'static str, value: &str) -> Result<(), DomainError>;
}

/// Accepts png/jpeg/svg+xml data URLs up to `MAX_ASSET_BYTES` decoded,
/// http(s) URLs, and relative `/assets/...` paths.
#[derive(Debug, Default)]
pub struct ImageAssetValidator;

#[async_trait]
impl AssetValidator for ImageAssetValidator {
    async fn validate(&self, field: &'static str, value: &str) -> Result<(), DomainError> {
        let value = value.trim();
        if value.is_empty() {
            return Err(DomainError::validation(field, "blank"));
        }
        if value.chars().any(char::is_whitespace) {
            return Err(DomainError::validation(field, "contains whitespace"));
        }

        if let Some(prefix) = DATA_URL_PREFIXES
            .iter()
            .find(|prefix| value.starts_with(**prefix))
        {
            let payload = &value[prefix.len()..];
            if payload.is_empty() {
                return Err(DomainError::validation(field, "empty data URL"));
            }
            let decoded = STANDARD
                .decode(payload)
                .map_err(|_| DomainError::validation(field, "invalid base64 payload"))?;
            if decoded.len() > MAX_ASSET_BYTES {
                return Err(DomainError::validation(
                    field,
                    format!("over the {MAX_ASSET_BYTES} byte limit"),
                ));
            }
            return Ok(());
        }
        if value.starts_with("data:") {
            return Err(DomainError::validation(field, "unsupported asset type"));
        }

        if value.len() > MAX_REFERENCE_CHARS {
            return Err(DomainError::validation(field, "reference too long"));
        }
        if has_reference_host(value) || is_assets_path(value) {
            return Ok(());
        }
        Err(DomainError::validation(field, "unsupported asset type"))
    }
}

/// Whether the value is an http(s) URL with a host.
fn has_reference_host(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.split(['/', '?', '#']).next().is_none_or(str::is_empty)
}

/// Whether the value is a `/assets/...` path without parent traversal.
fn is_assets_path(value: &str) -> bool {
    value
        .strip_prefix("/assets/")
        .is_some_and(|rest| !rest.is_empty() && !rest.split('/').any(|part| part == ".."))
}
