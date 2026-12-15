//! A panel user.

use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::email::Email;
use crate::password::PasswordHash;

/// An account that logs into the panel.
///
/// Fields are private and only read through accessors, so a caller cannot swap
/// the role flag or the hash without going through the domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    id: UserId,
    email: Email,
    password_hash: PasswordHash,
    is_admin: bool,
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

    /// Replace the stored hash, which happens after a password change.
    pub fn change_password(&mut self, hash: PasswordHash) {
        self.password_hash = hash;
    }

    /// Grant or revoke the administrative role.
    pub fn set_admin(&mut self, is_admin: bool) {
        self.is_admin = is_admin;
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
}
