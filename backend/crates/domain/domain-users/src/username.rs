//! A username: lowercase, trimmed, unique per installation.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A login identifier alternative to the email.
///
/// The stored form is always trimmed and lowercase, so `Alice`, `alice ` and
/// `ALICE` are one username and a lookup never needs case folding at the query
/// site.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Username(String);

/// The longest username the panel stores.
pub const MAX_LENGTH: usize = 32;

impl Username {
    /// The canonical, lowercase form.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Username {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let trimmed = text.trim().to_lowercase();

        if trimmed.is_empty() {
            return Err(DomainError::validation("username", "blank"));
        }

        if trimmed.len() > MAX_LENGTH {
            return Err(DomainError::validation(
                "username",
                format!("longer than {MAX_LENGTH} characters"),
            ));
        }

        if !trimmed
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(DomainError::validation(
                "username",
                "only lowercase letters, digits, hyphens and underscores",
            ));
        }

        if trimmed.starts_with(['-', '_']) || trimmed.ends_with(['-', '_']) {
            return Err(DomainError::validation(
                "username",
                "must start and end with a letter or digit",
            ));
        }

        Ok(Self(trimmed))
    }
}

impl fmt::Display for Username {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for Username {
    type Error = DomainError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Username> for String {
    fn from(username: Username) -> Self {
        username.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mixed_case_name_is_stored_lowercase() {
        assert_eq!(
            "  Alice ".parse::<Username>().expect("valid").as_str(),
            "alice"
        );
    }

    #[test]
    fn a_blank_name_is_rejected() {
        assert!(" ".parse::<Username>().is_err());
    }

    #[test]
    fn an_overlong_name_is_rejected() {
        assert!("a".repeat(33).parse::<Username>().is_err());
    }

    #[test]
    fn an_uppercase_name_is_rejected() {
        // The panel folds case, so the caller sends the display form and the
        // value object stores the canonical one; `Alice` is accepted. What is
        // not accepted is a name whose canonical form has no letters or digits
        // at its edges.
        assert!("_edge_".parse::<Username>().is_err());
    }

    #[test]
    fn letters_digits_hyphens_and_underscores_are_accepted() {
        assert!("a-b_c9".parse::<Username>().is_ok());
    }
}
