//! A panel user.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::email::Email;
use crate::password::PasswordHash;

/// An account that logs into the panel.
///
/// Fields are private and only read through accessors, so a caller cannot swap
/// the role flag or the hash without going through the domain.
///
/// `totp_secret` is `None` until the account activates 2FA and stays `None` while
/// activation is pending confirmation: the secret exists before the user proved
/// they can read codes from it, and [`User::confirm_totp`] is what makes it
/// count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    id: UserId,
    email: Email,
    password_hash: PasswordHash,
    is_admin: bool,
    totp_secret: Option<String>,
    pending_totp_secret: Option<String>,
    #[serde(default)]
    email_two_factor: bool,
}

impl User {
    /// Build a user from values that already passed their own validation.
    #[must_use]
    pub fn new(id: UserId, email: Email, password_hash: PasswordHash, is_admin: bool) -> Self {
        Self {
            id,
            email,
            password_hash,
            is_admin,
            totp_secret: None,
            pending_totp_secret: None,
            email_two_factor: false,
        }
    }
    /// The account identifier.
    #[must_use]
    pub fn id(&self) -> UserId {
        self.id
    }

    /// The address the account logs in with.
    #[must_use]
    pub fn email(&self) -> &Email {
        &self.email
    }

    /// The stored password hash.
    #[must_use]
    pub fn password_hash(&self) -> &PasswordHash {
        &self.password_hash
    }

    /// Whether the account administers the installation.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.is_admin
    }

    /// Whether 2FA is active, which is what makes a login need a code.
    #[must_use]
    pub fn totp_secret(&self) -> Option<&str> {
        self.totp_secret.as_deref()
    }

    /// The secret awaiting confirmation, while activation is pending.
    #[must_use]
    pub fn pending_totp_secret(&self) -> Option<&str> {
        self.pending_totp_secret.as_deref()
    }

    /// Replace the stored hash, which happens after a password change.
    pub fn change_password(&mut self, hash: PasswordHash) {
        self.password_hash = hash;
    }

    /// Change the address the account logs in with.
    pub fn change_email(&mut self, email: Email) {
        self.email = email;
    }

    /// Grant or revoke the administrative role.
    pub fn set_admin(&mut self, is_admin: bool) {
        self.is_admin = is_admin;
    }

    /// Restore the secrets read from storage.
    pub fn set_totp_secrets(&mut self, active: Option<String>, pending: Option<String>) {
        self.totp_secret = active;
        self.pending_totp_secret = pending;
    }

    /// Start 2FA activation: store the secret until the user confirms a code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when 2FA is already active, because a
    /// second activation would silently replace a working secret.
    pub fn begin_totp_activation(&mut self, secret: String) -> Result<(), DomainError> {
        if self.totp_secret.is_some() {
            return Err(DomainError::conflict("two-factor is already active"));
        }

        self.pending_totp_secret = Some(secret);
        Ok(())
    }

    /// Finish 2FA activation after the user proved they read a code from the
    /// pending secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no activation is pending.
    pub fn confirm_totp(&mut self) -> Result<(), DomainError> {
        let secret = self
            .pending_totp_secret
            .take()
            .ok_or_else(|| DomainError::conflict("no two-factor activation is pending"))?;

        self.totp_secret = Some(secret);
        Ok(())
    }

    /// Turn 2FA off and forget both secrets.
    pub fn deactivate_totp(&mut self) {
        self.totp_secret = None;
        self.pending_totp_secret = None;
    }

    /// Whether emailed one-time codes are a second factor for the account.
    #[must_use]
    pub fn email_two_factor(&self) -> bool {
        self.email_two_factor
    }

    /// Enable or disable the emailed second factor.
    pub fn set_email_two_factor(&mut self, enabled: bool) {
        self.email_two_factor = enabled;
    }

    /// Turn off every second factor, used when an administrator disables 2FA.
    pub fn disable_two_factor(&mut self) {
        self.totp_secret = None;
        self.pending_totp_secret = None;
        self.email_two_factor = false;
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn sample() -> User {
        User::new(
            UserId::new(),
            Email::from_str("user@example.com").expect("valid"),
            PasswordHash::from_encoded("$argon2id$hash").expect("valid"),
            false,
        )
    }

    #[test]
    fn administrator_is_distinguished_from_a_regular_user() {
        let admin = User::new(
            UserId::new(),
            Email::from_str("admin@example.com").expect("valid"),
            PasswordHash::from_encoded("$argon2id$hash").expect("valid"),
            true,
        );

        assert!(admin.is_admin());
        assert_ne!(admin.is_admin(), sample().is_admin());
    }

    #[test]
    fn record_carries_the_hash_and_no_plaintext() {
        let user = sample();

        assert_eq!(user.password_hash().as_str(), "$argon2id$hash");
    }

    #[test]
    fn changing_the_password_replaces_the_hash() {
        let mut user = sample();
        let replacement = PasswordHash::from_encoded("$argon2id$new").expect("valid");

        user.change_password(replacement);

        assert_eq!(user.password_hash().as_str(), "$argon2id$new");
    }

    #[test]
    fn two_factor_is_inactive_until_confirmed() {
        let mut user = sample();
        assert_eq_inactive(&user);

        user.begin_totp_activation("SECRET".to_owned())
            .expect("activation starts");

        // Pending, not active: a login still needs no code.
        assert_eq!(user.totp_secret(), None);
        assert_eq!(user.pending_totp_secret(), Some("SECRET"));

        user.confirm_totp().expect("confirmation finishes it");

        assert_eq!(user.totp_secret(), Some("SECRET"));
        assert_eq!(user.pending_totp_secret(), None);
    }

    fn assert_eq_inactive(user: &User) {
        assert_eq!(user.totp_secret(), None);
        assert_eq!(user.pending_totp_secret(), None);
    }

    #[test]
    fn a_second_activation_is_refused_while_one_is_active() {
        let mut user = sample();
        user.begin_totp_activation("FIRST".to_owned())
            .expect("starts");
        user.confirm_totp().expect("confirms");

        let error = user
            .begin_totp_activation("SECOND".to_owned())
            .expect_err("two-factor is already active");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
        assert_eq!(user.totp_secret(), Some("FIRST"));
    }

    #[test]
    fn confirming_without_a_pending_secret_is_refused() {
        let error = sample().confirm_totp().expect_err("nothing is pending");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }

    #[test]
    fn deactivation_forgets_both_secrets() {
        let mut user = sample();
        user.begin_totp_activation("SECRET".to_owned())
            .expect("starts");
        user.confirm_totp().expect("confirms");

        user.deactivate_totp();

        assert_eq_inactive(&user);
    }
}
