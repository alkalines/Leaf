//! The broker's allowlist policy: workload roots, images, networks, devices,
//! and capabilities, plus path and pattern validation helpers.

use std::path::{Component, Path, PathBuf};

use crate::error::BrokerError;

/// Host roots the broker never accepts as a workload root.
const FORBIDDEN_ROOTS: &[&str] = &[
    "/etc",
    "/proc",
    "/sys",
    "/dev",
    "/boot",
    "/root",
    "/run",
    "/var/run",
    "/var/lib/docker",
    "/var/lib/incus",
];

/// Container targets the broker never accepts as a mount target.
const SENSITIVE_TARGETS: &[&str] = &[
    "/etc",
    "/proc",
    "/sys",
    "/dev",
    "/boot",
    "/root",
    "/run",
    "/var/run",
    "/var/lib/docker",
    "/var/lib/incus",
];

/// The allowlist policy every Docker request is validated against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerPolicy {
    roots: Vec<PathBuf>,
    images: Vec<String>,
    networks: Vec<String>,
    devices: Vec<String>,
    capabilities: Vec<String>,
}

impl BrokerPolicy {
    /// Build a policy after validating and canonicalizing its allowlists.
    ///
    /// Workload roots must be existing absolute directories outside host
    /// system paths. Patterns are glob patterns (`*` and `?`) and must name at
    /// least one literal character, so a bare `*` is refused. Devices must be
    /// absolute paths under `/dev`, and capabilities are normalized to upper
    /// case without the `CAP_` prefix.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] or [`BrokerError::Malformed`] when a
    /// root or pattern is invalid.
    pub fn new(
        allowed_roots: Vec<PathBuf>,
        allowed_images: Vec<String>,
        allowed_networks: Vec<String>,
        allowed_devices: Vec<String>,
        allowed_capabilities: Vec<String>,
    ) -> Result<Self, BrokerError> {
        if allowed_roots.is_empty() {
            return Err(BrokerError::Refused {
                field: "allowed_roots".to_owned(),
                reason: "must name at least one workload root".to_owned(),
            });
        }
        let mut roots = Vec::with_capacity(allowed_roots.len());
        for root in allowed_roots {
            roots.push(validate_root(root)?);
        }

        let images = allowed_images
            .into_iter()
            .map(|pattern| validate_pattern("allowed_images", &pattern, PatternKind::Image))
            .collect::<Result<Vec<_>, _>>()?;
        let networks = allowed_networks
            .into_iter()
            .map(|pattern| validate_pattern("allowed_networks", &pattern, PatternKind::Network))
            .collect::<Result<Vec<_>, _>>()?;
        let devices = allowed_devices
            .into_iter()
            .map(|pattern| validate_pattern("allowed_devices", &pattern, PatternKind::Device))
            .collect::<Result<Vec<_>, _>>()?;
        let capabilities = allowed_capabilities
            .into_iter()
            .map(|name| normalize_capability("allowed_capabilities", &name))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            roots,
            images,
            networks,
            devices,
            capabilities,
        })
    }

    /// The canonicalized workload roots the broker may mount from.
    #[must_use]
    pub fn allowed_roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The allowed image patterns.
    #[must_use]
    pub fn allowed_images(&self) -> &[String] {
        &self.images
    }

    /// The allowed network patterns.
    #[must_use]
    pub fn allowed_networks(&self) -> &[String] {
        &self.networks
    }

    /// The allowed device path patterns.
    #[must_use]
    pub fn allowed_devices(&self) -> &[String] {
        &self.devices
    }

    /// The normalized allowed capability names.
    #[must_use]
    pub fn allowed_capabilities(&self) -> &[String] {
        &self.capabilities
    }

    /// Require an image reference to match an allowed pattern.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] when the image is invalid or not
    /// allowlisted.
    pub fn validate_image(&self, field: &str, image: &str) -> Result<(), BrokerError> {
        if image.is_empty() || image.len() > 256 {
            return Err(refused(field, "must be a non-empty image reference"));
        }
        if !image
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._/:@-".contains(character))
        {
            return Err(refused(
                field,
                "contains characters outside an image reference",
            ));
        }
        let valid_shape = image
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
            && !image.contains("//")
            && !image.ends_with(['/', ':', '@', '-', '.', '_']);
        if !valid_shape {
            return Err(refused(field, "is not a valid image reference"));
        }
        if !self
            .images
            .iter()
            .any(|pattern| glob_matches(pattern, image))
        {
            return Err(refused(field, "image is not allowlisted"));
        }
        Ok(())
    }

    /// Require a network name to match an allowed pattern and never `host`.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] when the network is disallowed.
    pub fn validate_network(&self, field: &str, network: &str) -> Result<(), BrokerError> {
        if network == "host" {
            return Err(refused(field, "host networking is not allowed"));
        }
        if network.is_empty() || network.len() > 64 {
            return Err(refused(field, "must name an allowlisted network"));
        }
        if !network
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character))
        {
            return Err(refused(field, "network name contains invalid characters"));
        }
        if !self
            .networks
            .iter()
            .any(|pattern| glob_matches(pattern, network))
        {
            return Err(refused(field, "network is not allowlisted"));
        }
        Ok(())
    }

    /// Require a host device path to match an allowed pattern.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] when the device is not allowlisted.
    pub fn validate_device(&self, field: &str, device: &str) -> Result<(), BrokerError> {
        let path = Path::new(device);
        if !path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir))
        {
            return Err(refused(field, "must be an absolute device path"));
        }
        if !self
            .devices
            .iter()
            .any(|pattern| glob_matches(pattern, device))
        {
            return Err(refused(field, "device is not allowlisted"));
        }
        Ok(())
    }

    /// Require a capability to be allowlisted.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] when the capability is not allowlisted.
    pub fn validate_capability(&self, field: &str, capability: &str) -> Result<(), BrokerError> {
        let normalized = normalize_capability(field, capability)?;
        if !self.capabilities.contains(&normalized) {
            return Err(refused(field, "capability is not allowlisted"));
        }
        Ok(())
    }

    /// Resolve a bind source and require it to stay under an allowed root.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] for a relative path, traversal, a
    /// sensitive host path, or a path that resolves outside the allowed roots.
    pub fn resolve_source(&self, field: &str, raw: &str) -> Result<PathBuf, BrokerError> {
        if raw.is_empty() {
            return Err(refused(field, "must not be empty"));
        }
        let path = Path::new(raw);
        validate_absolute_path(field, path)?;
        if is_forbidden_root(path) {
            return Err(refused(field, "must not be a host system path"));
        }
        let resolved = resolve_existing_prefix(field, path.to_path_buf())?;
        if is_forbidden_root(&resolved) {
            return Err(refused(field, "must not be a host system path"));
        }
        if !self.roots.iter().any(|root| resolved.starts_with(root)) {
            return Err(refused(
                field,
                "resolves outside the allowed workload roots",
            ));
        }
        Ok(resolved)
    }

    /// Require a container mount target to be an absolute, non-sensitive path.
    ///
    /// # Errors
    ///
    /// Returns [`BrokerError::Refused`] when the target is `/`, a sensitive
    /// host path, or not an absolute path.
    pub fn validate_target(&self, field: &str, raw: &str) -> Result<(), BrokerError> {
        if raw.is_empty() {
            return Err(refused(field, "must not be empty"));
        }
        let path = Path::new(raw);
        validate_absolute_path(field, path)?;
        if path == Path::new("/") {
            return Err(refused(field, "must not mount over the container root"));
        }
        if is_sensitive_target(path) {
            return Err(refused(field, "target is a sensitive host path"));
        }
        Ok(())
    }
}

/// The kind of pattern being validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PatternKind {
    Image,
    Network,
    Device,
}

fn refused(field: &str, reason: &str) -> BrokerError {
    BrokerError::Refused {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

fn malformed(field: &str, reason: &str) -> BrokerError {
    BrokerError::Malformed {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Reject a relative path or a `..` component.
fn validate_absolute_path(field: &str, path: &Path) -> Result<(), BrokerError> {
    if !path.is_absolute() {
        return Err(refused(field, "must be an absolute path"));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(refused(field, "must not contain `..`"));
    }
    Ok(())
}

fn validate_root(root: PathBuf) -> Result<PathBuf, BrokerError> {
    validate_absolute_path("allowed_roots", &root)?;
    if root == Path::new("/") || is_forbidden_root(&root) {
        return Err(refused("allowed_roots", "must not be a host system path"));
    }
    let resolved = resolve_existing_prefix("allowed_roots", root)?;
    if resolved == Path::new("/") || is_forbidden_root(&resolved) {
        return Err(refused("allowed_roots", "must not be a host system path"));
    }
    let metadata = std::fs::metadata(&resolved).map_err(|error| {
        malformed(
            "allowed_roots",
            &format!("cannot read workload root: {error}"),
        )
    })?;
    if !metadata.is_dir() {
        return Err(malformed("allowed_roots", "must be a directory"));
    }
    Ok(resolved)
}

fn validate_pattern(field: &str, pattern: &str, kind: PatternKind) -> Result<String, BrokerError> {
    if pattern.is_empty() || pattern.len() > 256 {
        return Err(refused(field, "pattern must not be empty or too long"));
    }
    if pattern.starts_with('*') {
        return Err(refused(field, "pattern must not start with a wildcard"));
    }
    if !pattern
        .chars()
        .any(|character| character.is_ascii_alphanumeric())
    {
        return Err(refused(field, "pattern must contain a literal character"));
    }
    let allowed_extra = match kind {
        PatternKind::Image => "._/:@-*?",
        PatternKind::Network => "_.-*?",
        PatternKind::Device => "._/-*?",
    };
    if !pattern
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || allowed_extra.contains(character))
    {
        return Err(refused(field, "pattern contains invalid characters"));
    }
    if kind == PatternKind::Device && (!pattern.starts_with("/dev/") || pattern.contains("..")) {
        return Err(refused(field, "device pattern must name a path under /dev"));
    }
    Ok(pattern.to_owned())
}

fn normalize_capability(field: &str, capability: &str) -> Result<String, BrokerError> {
    let upper = capability.to_ascii_uppercase();
    let normalized = upper.strip_prefix("CAP_").unwrap_or(&upper);
    if normalized.is_empty() || normalized.len() > 64 {
        return Err(refused(field, "capability name is invalid"));
    }
    if !normalized.chars().all(|character| {
        character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
    }) {
        return Err(refused(field, "capability name is invalid"));
    }
    Ok(normalized.to_owned())
}

/// Whether a path is a forbidden host system root or lies inside one.
#[must_use]
pub(crate) fn is_forbidden_root(path: &Path) -> bool {
    FORBIDDEN_ROOTS
        .iter()
        .any(|prefix| path == Path::new(prefix) || path.starts_with(prefix))
}

/// Whether a container target is a sensitive host path or lies inside one.
#[must_use]
fn is_sensitive_target(path: &Path) -> bool {
    SENSITIVE_TARGETS
        .iter()
        .any(|prefix| path == Path::new(prefix) || path.starts_with(prefix))
}

/// Canonicalize the deepest existing ancestor and append the missing suffix.
///
/// This resolves symlinks for the part of the path that exists, so a symlink
/// escape is caught even when the final path has not been created yet.
pub(crate) fn resolve_existing_prefix(field: &str, path: PathBuf) -> Result<PathBuf, BrokerError> {
    let mut suffix = Vec::new();
    let mut current = path;
    loop {
        match std::fs::canonicalize(&current) {
            Ok(mut resolved) => {
                for part in suffix.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = current.file_name().map(std::ffi::OsStr::to_os_string) else {
                    return Err(refused(field, "cannot resolve the path"));
                };
                suffix.push(name);
                if !current.pop() {
                    return Err(refused(field, "cannot resolve the path"));
                }
            }
            Err(error) => {
                return Err(malformed(field, &format!("cannot resolve path: {error}")));
            }
        }
    }
}

/// Match a glob pattern supporting `*` and `?` against a value.
#[must_use]
pub(crate) fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let value: Vec<char> = value.chars().collect();
    let (mut pattern_index, mut value_index) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_value = 0usize;

    while value_index < value.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == '?' || pattern[pattern_index] == value[value_index])
        {
            pattern_index += 1;
            value_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star = Some(pattern_index);
            star_value = value_index;
            pattern_index += 1;
        } else if let Some(star_index) = star {
            pattern_index = star_index + 1;
            star_value += 1;
            value_index = star_value;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards_and_literals() {
        assert!(glob_matches("pelican/*", "pelican/rust:1"));
        assert!(glob_matches("ip-*", "ip-10-0-0-1"));
        assert!(glob_matches("leaf-*", "leaf-abc"));
        assert!(glob_matches("leaf-install", "leaf-install"));
        assert!(!glob_matches("leaf-*", "ip-abc"));
        assert!(!glob_matches("pelican/*", "pelican"));
        assert!(glob_matches("a?c", "abc"));
        assert!(!glob_matches("a?c", "ac"));
        assert!(glob_matches("a*b*c", "axxbyyc"));
        assert!(!glob_matches("a*b*c", "axxbyy"));
    }

    #[test]
    fn capability_normalization_accepts_cap_prefix() {
        assert_eq!(
            normalize_capability("field", "cap_net_bind_service").expect("valid"),
            "NET_BIND_SERVICE"
        );
        assert_eq!(
            normalize_capability("field", "NET_BIND_SERVICE").expect("valid"),
            "NET_BIND_SERVICE"
        );
    }
}
