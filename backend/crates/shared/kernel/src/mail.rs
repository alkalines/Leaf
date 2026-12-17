//! The mail port: a message the panel asks a transport to deliver.

use crate::error::DomainError;

/// One outgoing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMail {
    /// The recipient address.
    pub to: String,
    /// The subject line.
    pub subject: String,
    /// The plain-text body.
    pub body: String,
}

impl OutgoingMail {
    /// Build a message.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the recipient, subject, or
    /// body is blank.
    pub fn new(
        to: impl Into<String>,
        subject: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let to = to.into();
        let subject = subject.into();
        let body = body.into();
        if to.trim().is_empty() {
            return Err(DomainError::validation("to", "blank"));
        }
        if subject.trim().is_empty() {
            return Err(DomainError::validation("subject", "blank"));
        }
        if body.trim().is_empty() {
            return Err(DomainError::validation("body", "blank"));
        }
        Ok(Self { to, subject, body })
    }
}

/// Delivers mail through the configured transport.
#[async_trait::async_trait]
pub trait Mailer: Send + Sync {
    /// Deliver one message.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure, usually [`DomainError::Unavailable`].
    async fn send(&self, mail: &OutgoingMail) -> Result<(), DomainError>;
}
