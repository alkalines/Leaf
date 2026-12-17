//! A panel user.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::email::Email;
use crate::password::PasswordHash;
use crate::profile::ProfilePreferences;
use crate::username::Username;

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
// A user genuinely carries independent security flags (admin, verified, 2FA
// methods); an enum would only rename the same fields.
#[allow(clippy::struct_excessive_bools)]
pub struct User {
    id: UserId,
    email: Email,
    password_hash: PasswordHash,
    is_admin: bool,
    totp_secret: Option<String>,
    pending_totp_secret: Option<String>,
    username: Option<Username>,
    profile: ProfilePreferences,
    email_verified: bool,
    external_id: Option<String>,
    externally_managed: bool,
    recovery_codes: Vec<String>,
    email_mfa_enabled: bool,
}

impl User {
    /// Build a user from values that already passed their own validation.
    ///
    /// # Panics
    ///
    /// Panics only if the empty default preferences were rejected, which would
    /// be a bug in `ProfilePreferences::new`.
    #[must_use]
    pub fn new(id: UserId, email: Email, password_hash: PasswordHash, is_admin: bool) -> Self {
        Self {
            id,
            email,
            password_hash,
            is_admin,
            totp_secret: None,
            pending_totp_secret: None,
            username: None,
            profile: ProfilePreferences::new(None, None, None, None)
                .expect("empty preferences are valid"),
            email_verified: false,
            external_id: None,
            externally_managed: false,
            recovery_codes: Vec::new(),
            email_mfa_enabled: false,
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
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] while the account is externally
    /// managed.
    pub fn change_password(&mut self, hash: PasswordHash) -> Result<(), DomainError> {
        if self.externally_managed {
            return Err(DomainError::Forbidden);
        }

        self.password_hash = hash;
        Ok(())
    }

    /// Change the address the account logs in with, which clears email
    /// verification.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] while the account is externally
    /// managed.
    pub fn change_email(&mut self, email: Email) -> Result<(), DomainError> {
        if self.externally_managed {
            return Err(DomainError::Forbidden);
        }

        self.email = email;
        self.email_verified = false;
        Ok(())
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

    /// Turn 2FA off and forget both secrets, the recovery codes and the email
    /// second factor.
    pub fn deactivate_totp(&mut self) {
        self.totp_secret = None;
        self.pending_totp_secret = None;
        self.recovery_codes.clear();
        self.email_mfa_enabled = false;
    }

    /// The username, when one is set.
    #[must_use]
    pub fn username(&self) -> Option<&Username> {
        self.username.as_ref()
    }

    /// Set or change the username.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] while the account is externally
    /// managed.
    pub fn set_username(&mut self, username: Username) -> Result<(), DomainError> {
        if self.externally_managed {
            return Err(DomainError::Forbidden);
        }

        self.username = Some(username);
        Ok(())
    }

    /// The profile preferences.
    #[must_use]
    pub fn profile(&self) -> &ProfilePreferences {
        &self.profile
    }

    /// Replace the profile preferences.
    pub fn set_profile(&mut self, profile: ProfilePreferences) {
        self.profile = profile;
    }

    /// Whether the email address has been verified.
    #[must_use]
    pub fn email_verified(&self) -> bool {
        self.email_verified
    }

    /// Mark the email address verified.
    pub fn verify_email(&mut self) {
        self.email_verified = true;
    }

    /// The external identifier, when the account comes from an outside
    /// directory.
    #[must_use]
    pub fn external_id(&self) -> Option<&str> {
        self.external_id.as_deref()
    }

    /// Whether an external system manages this account's credentials.
    #[must_use]
    pub fn externally_managed(&self) -> bool {
        self.externally_managed
    }

    /// Restore the external identity read from storage.
    pub fn set_external_identity(&mut self, external_id: Option<String>, externally_managed: bool) {
        self.external_id = external_id;
        self.externally_managed = externally_managed;
    }

    /// Replace the recovery codes, which happens when 2FA is activated or the
    /// user regenerates them.
    pub fn set_recovery_codes(&mut self, codes: Vec<String>) {
        self.recovery_codes = codes;
    }

    /// The stored recovery codes, hashed.
    #[must_use]
    pub fn recovery_codes(&self) -> &[String] {
        &self.recovery_codes
    }

    /// Consume one recovery code, removing it so it cannot be used twice.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the code does not match a
    /// remaining one.
    pub fn consume_recovery_code(&mut self, code: &str) -> Result<(), DomainError> {
        let Some(position) = self.recovery_codes.iter().position(|stored| stored == code) else {
            return Err(DomainError::Forbidden);
        };

        self.recovery_codes.remove(position);
        Ok(())
    }

    /// Whether the emailed-code second factor is enabled.
    #[must_use]
    pub fn email_mfa_enabled(&self) -> bool {
        self.email_mfa_enabled
    }

    /// Enable or disable the emailed-code second factor.
    pub fn set_email_mfa(&mut self, enabled: bool) {
        self.email_mfa_enabled = enabled;
    }

    /// Restore the state read from storage.
    pub fn restore(
        &mut self,
        username: Option<Username>,
        profile: ProfilePreferences,
        email_verified: bool,
        recovery_codes: Vec<String>,
        email_mfa_enabled: bool,
    ) {
        self.username = username;
        self.profile = profile;
        self.email_verified = email_verified;
        self.recovery_codes = recovery_codes;
        self.email_mfa_enabled = email_mfa_enabled;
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

        user.change_password(replacement).expect("changes");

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
