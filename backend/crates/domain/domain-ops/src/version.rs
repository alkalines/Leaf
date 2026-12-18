//! Dotted software version parsing and comparison.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;

/// A dotted numeric version, with pre-release and build metadata ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    parts: Vec<u64>,
}

impl Version {
    /// Parse `major[.minor[.patch...]]`, optionally prefixed with `v`.
    ///
    /// Returns `None` when any component is not a number, which is how the
    /// health checks treat a non-version software string as current.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let without_prefix = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let core = without_prefix
            .split(['-', '+'])
            .next()
            .unwrap_or(without_prefix);
        if core.is_empty() {
            return None;
        }

        let mut parts = Vec::new();
        for component in core.split('.') {
            if component.is_empty() {
                return None;
            }
            parts.push(component.parse::<u64>().ok()?);
        }
        while parts.len() > 1 && parts.last() == Some(&0) {
            parts.pop();
        }
        Some(Self { parts })
    }

    /// The numeric components, with trailing zeros removed.
    #[must_use]
    pub fn parts(&self) -> &[u64] {
        &self.parts
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts.cmp(&other.parts)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rendered = self
            .parts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".");
        formatter.write_str(&rendered)
    }
}

impl FromStr for Version {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text).ok_or_else(|| {
            DomainError::validation("version", format!("`{text}` is not a dotted version"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        let old = Version::parse("0.9.0").expect("a version");
        let current = Version::parse("1.0.0").expect("a version");
        let newer = Version::parse("1.10.0").expect("a version");

        assert!(old < current);
        assert!(current < newer);
        assert_eq!(
            Version::parse("1.2").expect("a version"),
            Version::parse("1.2.0").expect("a version")
        );
    }

    #[test]
    fn prefixes_and_suffixes_are_tolerated() {
        assert_eq!(
            Version::parse("v2.1.3-beta.1").expect("a version"),
            Version::parse("2.1.3").expect("a version")
        );
    }

    #[test]
    fn non_versions_are_not_parsed() {
        assert!(Version::parse("fake-agent/0.1.0").is_none());
        assert!(Version::parse("").is_none());
        assert!(Version::parse("1..2").is_none());
        assert!(Version::parse("1.x").is_none());
    }
}
