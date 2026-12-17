//! Single-use, expiring auth tokens: password reset, email verification,
//! two-factor challenges, emailed codes, and handoff tokens.

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

/// What a token authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenKind {
    /// Complete a password reset.
    PasswordReset,
    /// Verify an email address.
    EmailVerification,
    /// Complete a two-factor challenge.
    TwoFactorChallenge,
    /// An emailed one-time second-factor code.
    EmailCode,
    /// A signed session handoff from an external system.
    Handoff,
    /// A password reset link an administrator sent.
    AdminReset,
}

impl TokenKind {
    /// The stored wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PasswordReset => "password-reset",
            Self::EmailVerification => "email-verification",
            Self::TwoFactorChallenge => "two-factor-challenge",
            Self::EmailCode => "email-code",
            Self::Handoff => "handoff",
            Self::AdminReset => "admin-reset",
        }
    }

    /// Parse the stored form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown kind.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text {
            "password-reset" => Ok(Self::PasswordReset),
            "email-verification" => Ok(Self::EmailVerification),
            "two-factor-challenge" => Ok(Self::TwoFactorChallenge),
            "email-code" => Ok(Self::EmailCode),
            "handoff" => Ok(Self::Handoff),
            "admin-reset" => Ok(Self::AdminReset),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown token kind `{other}`"),
            )),
        }
    }
}

/// A single-use expiring token, stored by the digest of its secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthToken {
    id: leaf_kernel::id::TokenId,
    kind: TokenKind,
    user_id: UserId,
    token_hash: String,
    expires_at: Timestamp,
    used_at: Option<Timestamp>,
    created_at: Timestamp,
}

impl AuthToken {
    /// Build a token.
    #[must_use]
    pub fn new(
        id: leaf_kernel::id::TokenId,
        kind: TokenKind,
        user_id: UserId,
        token_hash: impl Into<String>,
        expires_at: Timestamp,
        created_at: Timestamp,
    ) -> Self {
        Self {
            id,
            kind,
            user_id,
            token_hash: token_hash.into(),
            expires_at,
            used_at: None,
            created_at,
        }
    }

    /// The token identifier.
    #[must_use]
    pub fn id(&self) -> leaf_kernel::id::TokenId {
        self.id
    }

    /// What the token authorizes.
    #[must_use]
    pub fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The user the token belongs to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The stored digest.
    #[must_use]
    pub fn token_hash(&self) -> &str {
        &self.token_hash
    }

    /// When the token expires.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// When the token was consumed, if it was.
    #[must_use]
    pub fn used_at(&self) -> Option<Timestamp> {
        self.used_at
    }

    /// When the token was created.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// Whether the token is usable at `now`.
    #[must_use]
    pub fn is_valid(&self, now: Timestamp) -> bool {
        self.used_at.is_none() && now < self.expires_at
    }

    /// Consume the token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the token is expired or already
    /// used.
    pub fn consume(&mut self, now: Timestamp) -> Result<(), DomainError> {
        if !self.is_valid(now) {
            return Err(DomainError::conflict("token is expired or already used"));
        }
        self.used_at = Some(now);
        Ok(())
    }

    /// Restore the consumed state read from storage.
    pub fn set_used_at(&mut self, used_at: Option<Timestamp>) {
        self.used_at = used_at;
    }
}
