//! SFTP login names: the panel account plus the server selector.
//!
//! The SFTP client presents `<account>@<server-uuid>` as its SSH username and
//! the panel-minted capability token as its password. The panel account is
//! `leaf-<user-uuid>`, the same login name the panel generates for a user's
//! SFTP credentials. The server selector is the server's full UUID so the
//! panel never guesses which server a login targets.

use std::fmt;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

/// The panel account an SFTP login names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SftpAccount(String);

impl SftpAccount {
    /// Build an account from a login name, refusing blanks and whitespace.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the account is blank or
    /// contains whitespace or control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.trim().is_empty()
            || value
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(DomainError::validation(
                "account",
                "must not be blank or contain whitespace",
            ));
        }
        Ok(Self(value))
    }

    /// The account the panel generates for `user_id`: `leaf-<user-uuid>`.
    #[must_use]
    pub fn for_user(user_id: UserId) -> Self {
        Self(format!("leaf-{user_id}"))
    }

    /// The account text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SftpAccount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The SFTP login name the client presents to the node endpoint:
/// `<account>@<server-uuid>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpLoginName {
    account: SftpAccount,
    server_id: ServerId,
}

impl SftpLoginName {
    /// Pair an account with the server it selects.
    #[must_use]
    pub fn new(account: SftpAccount, server_id: ServerId) -> Self {
        Self { account, server_id }
    }

    /// Parse a login name, splitting at the last `@` so an account may itself
    /// contain `@` (an email address) while the server selector is always the
    /// trailing server UUID.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name lacks a server
    /// selector, the account is blank or contains whitespace, or the selector
    /// is not a server UUID.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        let Some((account, selector)) = raw.rsplit_once('@') else {
            return Err(DomainError::validation(
                "username",
                "must be <account>@<server-uuid>",
            ));
        };
        let account = SftpAccount::new(account).map_err(|_| {
            DomainError::validation(
                "username",
                "account must not be blank or contain whitespace",
            )
        })?;
        let server_id = selector.parse::<ServerId>().map_err(|_| {
            DomainError::validation("username", "server selector must be a server UUID")
        })?;
        Ok(Self { account, server_id })
    }

    /// The panel account the login names.
    #[must_use]
    pub fn account(&self) -> &SftpAccount {
        &self.account
    }

    /// The server the login selects.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }
}

impl fmt::Display for SftpLoginName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}@{}", self.account, self.server_id)
    }
}
