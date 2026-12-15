//! `AuthService`: registration, login, the 2FA lifecycle, and password change.

use std::sync::Arc;

use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::password::{PasswordHasher, TotpProvider};

/// What a caller supplies to log in.
#[derive(Debug, Clone)]
pub struct Credentials {
    /// The address the account was registered with.
    pub email: String,
    /// The password as typed.
    pub password: String,
    /// The authenticator code, when the account has 2FA active.
    pub totp_code: Option<String>,
}

/// The result of a successful login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authenticated {
    /// The account that logged in.
    pub user: User,
}

/// What an account gets when it starts 2FA activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpActivation {
    /// The secret the authenticator app is given.
    pub secret: String,
    /// The `otpauth://` URI to scan.
    pub uri: String,
}

/// Accounts: registration, login, 2FA, and password change.
pub struct AuthService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
    totp: Arc<dyn TotpProvider>,
    clock: Arc<dyn Clock>,
}

impl AuthService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        users: Arc<dyn UserRepository>,
        hasher: Arc<dyn PasswordHasher>,
        totp: Arc<dyn TotpProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            users,
            hasher,
            totp,
            clock,
        }
    }

    /// Register a new account.
    ///
    /// The first account of an installation becomes its administrator, so a
    /// fresh panel has somebody who can register nodes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed address or blank
    /// password, and [`DomainError::Conflict`] when the address is taken.
    pub async fn register(&self, email: &str, password: &str) -> Result<User, DomainError> {
        let email: Email = email.parse()?;
        let hash = self.hasher.hash(password)?;

        if self.users.find_by_email(&email).await?.is_some() {
            return Err(DomainError::conflict("email already registered"));
        }

        let is_admin = self.users.list().await?.is_empty();
        let user = User::new(UserId::new(), email, hash, is_admin);

        self.users.create(&user).await?;

        Ok(user)
    }

    /// Log in with an email, a password, and a code when 2FA is active.
    ///
    /// Every failure reports the same error, so a caller cannot learn from it
    /// whether the address exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for wrong credentials or a missing or
    /// invalid code.
    pub async fn login(&self, credentials: &Credentials) -> Result<Authenticated, DomainError> {
        let email: Email = credentials
            .email
            .parse()
            .map_err(|_| DomainError::Forbidden)?;

        let Some(user) = self.users.find_by_email(&email).await? else {
            return Err(DomainError::Forbidden);
        };

        if !self
            .hasher
            .verify(&credentials.password, user.password_hash())
        {
            return Err(DomainError::Forbidden);
        }

        if let Some(secret) = user.totp_secret() {
            let code = credentials.totp_code.as_deref().unwrap_or_default();
            let now = unix_seconds(&self.clock);

            if !self.totp.verify_at(secret, code, now) {
                return Err(DomainError::Forbidden);
            }
        }

        Ok(Authenticated { user })
    }

    /// Start 2FA activation for an account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account and
    /// [`DomainError::Conflict`] when 2FA is already active.
    pub async fn begin_totp_activation(&self, id: UserId) -> Result<TotpActivation, DomainError> {
        let mut user = self.load(id).await?;
        let secret = self.totp.generate_secret()?;

        user.begin_totp_activation(secret.clone())?;
        let uri = self.totp.otpauth_uri(&secret, user.email().as_str())?;

        self.users.update(&user).await?;

        Ok(TotpActivation { secret, uri })
    }

    /// Finish 2FA activation with a code from the pending secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Conflict`] when nothing is pending, and
    /// [`DomainError::Validation`] when the code does not verify.
    pub async fn confirm_totp_activation(&self, id: UserId, code: &str) -> Result<(), DomainError> {
        let mut user = self.load(id).await?;
        let secret = user
            .pending_totp_secret()
            .ok_or_else(|| DomainError::conflict("no two-factor activation is pending"))?
            .to_owned();

        if !self
            .totp
            .verify_at(&secret, code, unix_seconds(&self.clock))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        user.confirm_totp()?;
        self.users.update(&user).await
    }

    /// Turn 2FA off, which requires a valid code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Conflict`] when 2FA is not active, and
    /// [`DomainError::Validation`] for a code that does not verify.
    pub async fn deactivate_totp(&self, id: UserId, code: &str) -> Result<(), DomainError> {
        let mut user = self.load(id).await?;
        let secret = user
            .totp_secret()
            .ok_or_else(|| DomainError::conflict("two-factor is not active"))?
            .to_owned();

        if !self
            .totp
            .verify_at(&secret, code, unix_seconds(&self.clock))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        user.deactivate_totp();
        self.users.update(&user).await
    }

    /// Change a password, which requires the current one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account and
    /// [`DomainError::Validation`] when the current password is wrong or the new
    /// one is blank.
    pub async fn change_password(
        &self,
        id: UserId,
        current: &str,
        replacement: &str,
    ) -> Result<(), DomainError> {
        let mut user = self.load(id).await?;

        if !self.hasher.verify(current, user.password_hash()) {
            return Err(DomainError::validation(
                "current_password",
                "does not match",
            ));
        }

        let hash: PasswordHash = self.hasher.hash(replacement)?;
        user.change_password(hash);
        self.users.update(&user).await
    }

    /// Every account, which only an administrator reads.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_users(&self) -> Result<Vec<User>, DomainError> {
        self.users.list().await
    }

    /// Remove an account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn delete_user(&self, id: UserId) -> Result<(), DomainError> {
        self.load(id).await?;
        self.users.delete(id).await
    }

    /// Change the address an account logs in with.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Validation`] for a malformed address, and
    /// [`DomainError::Conflict`] when another account holds it.
    pub async fn change_email(&self, id: UserId, email: &str) -> Result<(), DomainError> {
        let parsed: Email = email.parse()?;
        let mut user = self.load(id).await?;

        if self
            .users
            .find_by_email(&parsed)
            .await?
            .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("email already registered"));
        }

        user.change_email(parsed);
        self.users.update(&user).await
    }

    /// Grant or revoke the administrative role.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn set_admin(&self, id: UserId, is_admin: bool) -> Result<(), DomainError> {
        let mut user = self.load(id).await?;
        user.set_admin(is_admin);
        self.users.update(&user).await
    }

    /// Read an account by id, which the HTTP layer needs on every request.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn find_user(&self, id: UserId) -> Result<User, DomainError> {
        self.load(id).await
    }

    async fn load(&self, id: UserId) -> Result<User, DomainError> {
        self.users
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))
    }
}

/// The instant the clock reads, in whole seconds.
///
/// A pre-epoch instant saturates to zero: no code is valid then anyway, and
/// wrapping would compare against a timestamp centuries away.
fn unix_seconds(clock: &Arc<dyn Clock>) -> u64 {
    u64::try_from(clock.now().as_second()).unwrap_or_default()
}
