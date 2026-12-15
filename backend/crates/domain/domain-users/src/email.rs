//! An email address, validated once at construction.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A user's email address.
///
/// The address is validated when the value is built, so an invalid address
/// cannot travel between layers. Comparison and hashing use the address
/// verbatim; the panel does not fold case, because the database holds the
/// canonical form the account was created with.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Email(String);

impl Email {
    /// Borrow the address as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Email {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (local, domain) = text
            .split_once('@')
            .ok_or_else(|| DomainError::validation("email", "missing @"))?;

        if local.is_empty() {
            return Err(DomainError::validation("email", "empty local part"));
        }

        // One @ splits the address; a second one means the domain is malformed.
        if domain.is_empty() || domain.contains('@') {
            return Err(DomainError::validation("email", "malformed domain"));
        }

        if !domain.contains('.') {
            return Err(DomainError::validation("email", "domain has no dot"));
        }

        if text.chars().any(char::is_whitespace) {
            return Err(DomainError::validation("email", "contains whitespace"));
        }

        Ok(Self(text.to_owned()))
    }
}

impl fmt::Display for Email {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl TryFrom<String> for Email {
    type Error = DomainError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::from_str(&text)
    }
}

impl From<Email> for String {
    fn from(email: Email) -> Self {
        email.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_email_is_accepted_and_carries_the_address() {
        let email = Email::from_str("user@example.com").expect("a valid address");

        assert_eq!(email.as_str(), "user@example.com");
        assert_eq!(email.to_string(), "user@example.com");
    }

    #[test]
    fn malformed_email_is_rejected() {
        let error = Email::from_str("not-an-email").expect_err("no @ or domain");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "email"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn address_without_domain_is_rejected() {
        let error = Email::from_str("user@").expect_err("an empty domain is not an address");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn address_without_local_part_is_rejected() {
        let error = Email::from_str("@example.com").expect_err("an empty local part");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn address_with_two_at_signs_is_rejected() {
        let error = Email::from_str("user@ex@ample.com").expect_err("two @ is malformed");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn address_without_a_dotted_domain_is_rejected() {
        let error = Email::from_str("user@localhost").expect_err("no dot in the domain");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }
}
