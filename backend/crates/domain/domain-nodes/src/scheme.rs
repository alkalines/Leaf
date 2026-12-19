//! The scheme a node's daemon API is reached over.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The scheme the daemon API uses. The set is closed: anything other than
/// HTTP or HTTPS is rejected at the boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeScheme {
    /// Plain HTTP, used behind a TLS-terminating proxy.
    Http,
    /// HTTPS, the default.
    #[default]
    Https,
}

impl NodeScheme {
    /// Every scheme, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Http, Self::Https]
    }

    /// The wire form of the scheme.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

impl fmt::Display for NodeScheme {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for NodeScheme {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "http" => Ok(Self::Http),
            "https" => Ok(Self::Https),
            other => Err(DomainError::validation(
                "scheme",
                format!("unknown scheme `{other}`"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scheme_round_trips_through_its_wire_form() {
        for scheme in NodeScheme::all() {
            assert_eq!(
                NodeScheme::from_str(scheme.as_str()).expect("a known scheme"),
                scheme
            );
            assert_eq!(scheme.to_string(), scheme.as_str());
        }
    }

    #[test]
    fn unknown_scheme_is_rejected() {
        let error = NodeScheme::from_str("ftp").expect_err("not a scheme in the set");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "scheme"),
            "unexpected error: {error}"
        );
    }
}
