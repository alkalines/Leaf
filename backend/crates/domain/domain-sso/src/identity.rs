//! A linked external identity: one provider subject bound to one user.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

/// An external identity linked to a panel account.
///
/// The subject is unique across the installation: one provider identity
/// can belong to at most one account, which is what makes linking an
/// already-linked identity a refusal rather than a silent takeover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedIdentity {
    user_id: UserId,
    provider_id: String,
    subject: String,
    email: Option<String>,
}

impl LinkedIdentity {
    /// Build a link.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` for a blank provider id or subject.
    pub fn new(
        user_id: UserId,
        provider_id: impl Into<String>,
        subject: impl Into<String>,
        email: Option<String>,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        if provider_id.trim().is_empty() {
            return Err(DomainError::validation("provider_id", "blank"));
        }
        let subject = subject.into();
        if subject.trim().is_empty() {
            return Err(DomainError::validation("subject", "blank"));
        }
        Ok(Self {
            user_id,
            provider_id,
            subject,
            email: email.filter(|value| !value.trim().is_empty()),
        })
    }

    /// The account this identity signs in as.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The provider slug the identity came through.
    #[must_use]
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    /// The subject identifier at the provider.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The email the provider reported, when it reported one.
    #[must_use]
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_subject_is_rejected() {
        let error =
            LinkedIdentity::new(UserId::new(), "oidc", "  ", None).expect_err("subject required");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "subject",
                    ..
                }
            ),
            "{error}"
        );
    }
}
