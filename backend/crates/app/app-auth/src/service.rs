//! `AuthService`: registration, login and the two-step challenge, the 2FA
//! lifecycle, recovery codes, password reset, email verification and change,
//! and profile and username changes.

use std::sync::Arc;

use domain_audit::{
    Actor, AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, AuthMethod, FieldChange,
};
use domain_notifications::{NotificationEvent, Notifier};
use domain_sessions::SessionRepository;
use domain_users::{
    AppearanceMode, AuthSettingsRepository, AuthToken, DirectoryAuthenticator, Email, LdapSettings,
    LoginThrottle, PasswordHash, ProfilePreferences, TokenKind, TokenRepository, User,
    UserRepository, Username,
};
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, TokenId, UserId};
use leaf_kernel::policy::SessionPolicy;
use serde_json::{Value, json};

use crate::email_log::EmailChangeLog;
use crate::password::{PasswordHasher, TotpProvider};
use crate::ports::{CaptchaVerifier, Mailer, SecretGenerator};
use crate::throttle::LoginThrottleState;

/// How many email changes a user may make in the rolling window.
pub const EMAIL_CHANGE_LIMIT: u64 = 3;
/// The rolling window for email changes.
pub const EMAIL_CHANGE_WINDOW_HOURS: i64 = 24;
/// How long a password-reset or verification token stays valid.
pub const TOKEN_TTL_MINUTES: i64 = 30;
/// How long a two-factor challenge stays valid.
pub const CHALLENGE_TTL_MINUTES: i64 = 5;
/// How many recovery codes are issued.
pub const RECOVERY_CODE_COUNT: usize = 10;

/// The ports the auth service needs.
pub struct AuthPorts {
    /// Account storage.
    pub users: Arc<dyn UserRepository>,
    /// Single-use token storage.
    pub tokens: Arc<dyn TokenRepository>,
    /// Device-session storage, for revocation on credential change.
    pub sessions: Arc<dyn SessionRepository>,
    /// Email-change activity, for throttling.
    pub email_changes: Arc<dyn EmailChangeLog>,
    /// Password hashing.
    pub hasher: Arc<dyn PasswordHasher>,
    /// TOTP generation and verification.
    pub totp: Arc<dyn TotpProvider>,
    /// Secret and digest generation.
    pub secrets: Arc<dyn SecretGenerator>,
    /// Outbound mail.
    pub mailer: Arc<dyn Mailer>,
    /// Login captcha.
    pub captcha: Arc<dyn CaptchaVerifier>,
    /// LDAP directory authentication.
    pub directory: Arc<dyn DirectoryAuthenticator>,
    /// LDAP and login-throttle settings.
    pub settings: Arc<dyn AuthSettingsRepository>,
    /// Authenticated encryption for the LDAP bind password.
    pub cipher: Arc<dyn SecretCipher>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The audit ledger.
    pub audit: Arc<dyn AuditSink>,
}

/// What a caller supplies to register.
#[derive(Debug, Clone)]
pub struct RegisterInput {
    /// The address to register.
    pub email: String,
    /// The username, when the caller chose one; derived from the email
    /// otherwise.
    pub username: Option<String>,
    /// The password as typed.
    pub password: String,
    /// The display name, when supplied.
    pub display_name: Option<String>,
    /// The captcha response, when the installation enables captcha.
    pub captcha_response: Option<String>,
}

/// What a caller supplies to log in.
#[derive(Debug, Clone)]
pub struct LoginInput {
    /// The email or username.
    pub identifier: String,
    /// The password as typed.
    pub password: String,
    /// The captcha response, when the provider is enabled.
    pub captcha_response: Option<String>,
    /// The client address, used to scope login throttling.
    pub client_ip: Option<String>,
}

/// The result of a login attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginOutcome {
    /// The account is authenticated without a second factor.
    Authenticated(Box<User>),
    /// The password matched and a second factor is required.
    Challenge(Box<Challenge>),
}

/// The second-factor challenge a login returns when 2FA is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    /// The opaque challenge token to present at verification.
    pub token: String,
    /// The second-factor methods the account can use.
    pub methods: Vec<ChallengeMethod>,
}

/// A second-factor method offered by a challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeMethod {
    /// An authenticator-app code.
    Totp,
    /// A code emailed to the account.
    Email,
    /// A single-use recovery code.
    Recovery,
}

/// What a caller supplies to complete a challenge.
#[derive(Debug, Clone)]
pub struct ChallengeVerification {
    /// The challenge token from the login response.
    pub token: String,
    /// The code, from the authenticator app, email, or a recovery code.
    pub code: String,
}

/// What an account gets when it starts 2FA activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpActivation {
    /// The secret the authenticator app is given.
    pub secret: String,
    /// The `otpauth://` URI to scan.
    pub uri: String,
}

/// What the login response reports for the caller's session policy.
#[derive(Debug, Clone, Copy)]
pub struct LoginPolicy {
    /// Whether the account's two-factor enrollment satisfies the installation
    /// requirement.
    pub two_factor_required: bool,
    /// Session lifetimes.
    pub sessions: SessionPolicy,
}

/// Accounts: registration, login, 2FA, reset, and account changes.
pub struct AuthService {
    ports: AuthPorts,
    throttle_state: LoginThrottleState,
    notifier: Option<Arc<dyn Notifier>>,
}

impl AuthService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(ports: AuthPorts) -> Self {
        Self {
            ports,
            throttle_state: LoginThrottleState::default(),
            notifier: None,
        }
    }

    /// Attach the notifier used for account events.
    ///
    /// The notifier's contract is infallible, so a delivery failure never
    /// fails the account action that triggered it.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    async fn notify(&self, recipient: UserId, event: NotificationEvent) {
        if let Some(notifier) = &self.notifier {
            notifier.notify(recipient, event).await;
        }
    }

    /// Register a new account with an email and password only.
    ///
    /// The username is derived from the email local part, so an existing
    /// caller keeps working while every account still has a username.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed address, blank
    /// password or bad username, and [`DomainError::Conflict`] when the email
    /// or username is taken.
    pub async fn register(&self, email: &str, password: &str) -> Result<User, DomainError> {
        self.register_account(RegisterInput {
            email: email.to_owned(),
            username: None,
            password: password.to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
    }

    /// Register a new account.
    ///
    /// The first account of an installation becomes its administrator, so a
    /// fresh panel has somebody who can register nodes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed address or username,
    /// a blank password or display name, and [`DomainError::Conflict`] when the
    /// email or username is taken.
    pub async fn register_account(&self, input: RegisterInput) -> Result<User, DomainError> {
        self.verify_captcha(input.captcha_response.as_deref())?;
        let email: Email = input.email.parse()?;
        let hash = self.ports.hasher.hash(&input.password)?;

        if self.ports.users.find_by_email(&email).await?.is_some() {
            return Err(DomainError::conflict("email already registered"));
        }

        let username_text = match input.username {
            Some(text) => text,
            None => derive_username(&input.email),
        };
        let username: Username = username_text.parse()?;
        if self
            .ports
            .users
            .find_by_username(&username)
            .await?
            .is_some()
        {
            return Err(DomainError::conflict("username already taken"));
        }

        let is_admin = self.ports.users.list().await?.is_empty();
        let mut user = User::new(UserId::new(), email, hash, is_admin);
        user.set_username(username)?;
        if let Some(display_name) = input.display_name {
            let profile = ProfilePreferences::new(Some(display_name), None, None, None)?;
            user.set_profile(profile);
        }

        self.ports.users.create(&user).await?;

        let context = AuditContext::from_actor(user_actor(&user, AuthMethod::Password));
        let draft = context
            .draft(AuditEvent::UserCreated, self.ports.clock.now())
            .with_subject(user_subject(&user))
            .with_properties(json!({ "is_admin": user.is_admin() }));
        self.ports.audit.append(&draft).await?;
        self.notify(user.id(), NotificationEvent::AccountCreated)
            .await;

        Ok(user)
    }

    /// Log in with an email or username and a password.
    ///
    /// When two-factor is active the result is a challenge instead of a
    /// session. Every credential failure reports the same error, so a caller
    /// cannot learn whether the identifier exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid captcha,
    /// [`DomainError::RateLimited`] while throttled, and
    /// [`DomainError::Forbidden`] for wrong credentials.
    pub async fn login(&self, input: &LoginInput) -> Result<LoginOutcome, DomainError> {
        self.verify_captcha(input.captcha_response.as_deref())?;

        let now = self.ports.clock.now();
        let throttle = self.ports.settings.load_login_throttle().await?;
        let key = throttle_key(input);
        self.throttle_state.check(&key, throttle, now)?;

        let Some(user) = self.find_by_identifier(&input.identifier).await? else {
            self.throttle_state.record_failure(&key, throttle, now);
            self.record_credential_failure(input).await?;
            return Err(DomainError::Forbidden);
        };

        let password_matches = match self.ports.settings.load_ldap().await? {
            Some(ldap) if ldap.is_enabled() => match self
                .ports
                .directory
                .verify(&ldap, user.email().as_str(), &input.password)
                .await
            {
                Ok(()) => true,
                Err(DomainError::Forbidden) => false,
                Err(other) => return Err(other),
            },
            _ => self
                .ports
                .hasher
                .verify(&input.password, user.password_hash()),
        };
        if !password_matches {
            self.throttle_state.record_failure(&key, throttle, now);
            self.record_credential_failure(input).await?;
            return Err(DomainError::Forbidden);
        }
        self.throttle_state.clear(&key);

        let two_factor_active = user.totp_secret().is_some() || user.email_mfa_enabled();
        if !two_factor_active {
            return Ok(LoginOutcome::Authenticated(Box::new(user)));
        }

        let token = self
            .issue_token(
                user.id(),
                TokenKind::TwoFactorChallenge,
                CHALLENGE_TTL_MINUTES,
            )
            .await?;

        let mut methods = Vec::new();
        if user.totp_secret().is_some() {
            methods.push(ChallengeMethod::Totp);
        }
        if user.email_mfa_enabled() {
            methods.push(ChallengeMethod::Email);
            let code = self.issue_email_code(user.id()).await?;
            self.ports
                .mailer
                .send_two_factor_code(user.email().as_str(), &code)
                .await?;
        }
        if !user.recovery_codes().is_empty() {
            methods.push(ChallengeMethod::Recovery);
        }

        Ok(LoginOutcome::Challenge(Box::new(Challenge {
            token,
            methods,
        })))
    }

    /// Complete a two-factor challenge with a TOTP, recovery, or emailed code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an unknown or expired challenge
    /// or a wrong code.
    pub async fn verify_challenge(
        &self,
        input: &ChallengeVerification,
    ) -> Result<User, DomainError> {
        let now = self.ports.clock.now();
        let digest = self.ports.secrets.digest(&input.token);
        let Some(mut challenge) = self.ports.tokens.find_by_hash(&digest).await? else {
            let context = AuditContext::anonymous("two-factor-challenge");
            self.record_login_failure(&context, None, "token").await?;
            return Err(DomainError::Forbidden);
        };

        if challenge.kind() != TokenKind::TwoFactorChallenge || !challenge.is_valid(now) {
            let context = AuditContext::anonymous("two-factor-challenge");
            let subject = AuditSubject::user(challenge.user_id(), None);
            self.record_login_failure(&context, Some(subject), "token")
                .await?;
            return Err(DomainError::Forbidden);
        }

        let mut user = self.load(challenge.user_id()).await?;

        if let Some(secret) = user.totp_secret()
            && self
                .ports
                .totp
                .verify_at(secret, &input.code, unix_seconds(now))
        {
            challenge.consume(now)?;
            self.ports.tokens.update(&challenge).await?;
            return Ok(user);
        }

        if user.email_mfa_enabled() && self.consume_email_code(user.id(), &input.code, now).await? {
            challenge.consume(now)?;
            self.ports.tokens.update(&challenge).await?;
            return Ok(user);
        }

        let recovery_digest = self.ports.secrets.digest(&input.code);
        if user.consume_recovery_code(&recovery_digest).is_ok() {
            self.ports.users.update(&user).await?;
            challenge.consume(now)?;
            self.ports.tokens.update(&challenge).await?;
            return Ok(user);
        }

        let context = AuditContext::from_actor(user_actor(&user, AuthMethod::Password));
        self.record_login_failure(&context, Some(user_subject(&user)), "code")
            .await?;
        Err(DomainError::Forbidden)
    }

    /// Request a password reset link for an email.
    ///
    /// The response is uniform: an unknown address succeeds silently.
    ///
    /// # Errors
    ///
    /// Propagates storage and mail failures.
    pub async fn request_password_reset(&self, email: &str) -> Result<(), DomainError> {
        let Ok(email) = email.parse::<Email>() else {
            return Ok(());
        };

        let Some(user) = self.ports.users.find_by_email(&email).await? else {
            return Ok(());
        };

        let token = self
            .issue_token(user.id(), TokenKind::PasswordReset, TOKEN_TTL_MINUTES)
            .await?;
        self.ports
            .mailer
            .send_password_reset(user.email().as_str(), &token)
            .await
    }

    /// Complete a password reset with a single-use token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] for an expired or used token,
    /// [`DomainError::Forbidden`] for an externally managed account, and
    /// [`DomainError::Validation`] for a blank password.
    pub async fn reset_password(&self, token: &str, new_password: &str) -> Result<(), DomainError> {
        let now = self.ports.clock.now();
        let digest = self.ports.secrets.digest(token);
        let Some(mut record) = self.ports.tokens.find_by_hash(&digest).await? else {
            return Err(DomainError::Conflict(
                "token is expired or already used".to_owned(),
            ));
        };

        if record.kind() != TokenKind::PasswordReset {
            return Err(DomainError::Conflict(
                "token is not a reset token".to_owned(),
            ));
        }

        record.consume(now)?;
        let mut user = self.load(record.user_id()).await?;
        let hash: PasswordHash = self.ports.hasher.hash(new_password)?;
        user.change_password(hash)?;
        self.ports.users.update(&user).await?;
        self.ports.tokens.update(&record).await?;

        // A reset signs out every existing session.
        let revoked = self.ports.sessions.delete_by_user(user.id()).await?;
        let context = AuditContext::from_actor(user_actor(&user, AuthMethod::Token));
        self.record_password_changed(&context, &user, "reset", revoked)
            .await?;
        self.notify(user.id(), NotificationEvent::PasswordChanged)
            .await;

        Ok(())
    }

    /// Send an email-verification link for an account.
    ///
    /// # Errors
    ///
    /// Propagates storage and mail failures.
    pub async fn request_email_verification(&self, id: UserId) -> Result<(), DomainError> {
        let user = self.load(id).await?;
        let token = self
            .issue_token(id, TokenKind::EmailVerification, TOKEN_TTL_MINUTES)
            .await?;
        self.ports
            .mailer
            .send_email_verification(user.email().as_str(), &token)
            .await
    }

    /// Complete email verification with a single-use token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] for an expired or used token.
    pub async fn verify_email(&self, token: &str) -> Result<(), DomainError> {
        let now = self.ports.clock.now();
        let digest = self.ports.secrets.digest(token);
        let Some(mut record) = self.ports.tokens.find_by_hash(&digest).await? else {
            return Err(DomainError::Conflict(
                "token is expired or already used".to_owned(),
            ));
        };

        if record.kind() != TokenKind::EmailVerification {
            return Err(DomainError::Conflict(
                "token is not a verification token".to_owned(),
            ));
        }

        record.consume(now)?;
        let mut user = self.load(record.user_id()).await?;
        user.verify_email();
        self.ports.users.update(&user).await?;
        self.ports.tokens.update(&record).await?;

        Ok(())
    }

    /// Change the account's email, throttled and requiring the current
    /// password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a wrong password or an externally
    /// managed account, [`DomainError::TooManyRequests`] past the rolling limit,
    /// [`DomainError::Conflict`] when the address is taken, and
    /// [`DomainError::Validation`] for a malformed address.
    pub async fn change_email(
        &self,
        actor: impl Into<AuditContext>,
        current_password: &str,
        new_email: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let parsed: Email = new_email.parse()?;
        let mut user = self.load(id).await?;

        if user.externally_managed() {
            return Err(DomainError::Forbidden);
        }

        if !self
            .ports
            .hasher
            .verify(current_password, user.password_hash())
        {
            return Err(DomainError::Forbidden);
        }

        if user.email() == &parsed {
            return Ok(());
        }

        let now = self.ports.clock.now();
        let since = now - SignedDuration::from_hours(EMAIL_CHANGE_WINDOW_HOURS);
        if self.ports.email_changes.count_since(id, since).await? >= EMAIL_CHANGE_LIMIT {
            return Err(DomainError::TooManyRequests(
                "too many email changes in 24 hours".to_owned(),
            ));
        }

        if self
            .ports
            .users
            .find_by_email(&parsed)
            .await?
            .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("email already registered"));
        }

        let old = user.email().as_str().to_owned();
        user.change_email(parsed.clone())?;
        self.ports.users.update(&user).await?;
        self.ports
            .email_changes
            .record(id, &old, parsed.as_str(), now)
            .await?;

        let change = FieldChange::diff(
            "email",
            Some(Value::String(old)),
            Some(Value::String(parsed.as_str().to_owned())),
        );
        if let Some(change) = change {
            let draft = context
                .draft(AuditEvent::UserEmailChanged, now)
                .with_subject(user_subject(&user))
                .with_changes(vec![change]);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Change the account's username, requiring the current password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a wrong password or an externally
    /// managed account, [`DomainError::Conflict`] when taken, and
    /// [`DomainError::Validation`] for an invalid username.
    pub async fn change_username(
        &self,
        actor: impl Into<AuditContext>,
        current_password: &str,
        username: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let parsed: Username = username.parse()?;
        let mut user = self.load(id).await?;

        if user.externally_managed() {
            return Err(DomainError::Forbidden);
        }

        if !self
            .ports
            .hasher
            .verify(current_password, user.password_hash())
        {
            return Err(DomainError::Forbidden);
        }

        if self
            .ports
            .users
            .find_by_username(&parsed)
            .await?
            .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("username already taken"));
        }

        let previous = user
            .username()
            .map(|current| Value::String(current.as_str().to_owned()));
        user.set_username(parsed.clone())?;
        self.ports.users.update(&user).await?;

        let change = FieldChange::diff(
            "username",
            previous,
            Some(Value::String(parsed.as_str().to_owned())),
        );
        if let Some(change) = change {
            let draft = context
                .draft(AuditEvent::UserProfileUpdated, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(vec![change]);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Change an account's username as an administrator, without the
    /// password check.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Conflict`] when taken, and [`DomainError::Validation`]
    /// for an invalid username.
    pub async fn change_username_as_admin(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
        username: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let parsed: Username = username.parse()?;
        let mut user = self.load(id).await?;

        if self
            .ports
            .users
            .find_by_username(&parsed)
            .await?
            .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("username already taken"));
        }

        let previous = user
            .username()
            .map(|current| Value::String(current.as_str().to_owned()));
        user.set_username(parsed.clone())?;
        self.ports.users.update(&user).await?;

        let change = FieldChange::diff(
            "username",
            previous,
            Some(Value::String(parsed.as_str().to_owned())),
        );
        if let Some(change) = change {
            let draft = context
                .draft(AuditEvent::UserUpdated, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(vec![change]);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Look up an account by username.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn find_by_username(&self, username: &str) -> Result<Option<User>, DomainError> {
        let parsed: Username = username.parse()?;
        self.ports.users.find_by_username(&parsed).await
    }

    /// Replace the account's profile preferences.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for invalid preference values.
    pub async fn update_profile(
        &self,
        actor: impl Into<AuditContext>,
        preferences: ProfilePreferences,
    ) -> Result<User, DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;
        let changes = profile_changes(user.profile(), &preferences);
        user.set_profile(preferences);
        self.ports.users.update(&user).await?;

        if !changes.is_empty() {
            let draft = context
                .draft(AuditEvent::UserProfileUpdated, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(changes);
            self.ports.audit.append(&draft).await?;
        }

        Ok(user)
    }

    /// Start 2FA activation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account and
    /// [`DomainError::Conflict`] when 2FA is already active.
    pub async fn begin_totp_activation(&self, id: UserId) -> Result<TotpActivation, DomainError> {
        let mut user = self.load(id).await?;
        let secret = self.ports.totp.generate_secret()?;

        user.begin_totp_activation(secret.clone())?;
        let uri = self
            .ports
            .totp
            .otpauth_uri(&secret, user.email().as_str())?;

        self.ports.users.update(&user).await?;

        Ok(TotpActivation { secret, uri })
    }

    /// Finish 2FA activation with a code from the pending secret, issuing
    /// recovery codes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Conflict`] when nothing is pending, and
    /// [`DomainError::Validation`] when the code does not verify.
    pub async fn confirm_totp_activation(
        &self,
        actor: impl Into<AuditContext>,
        code: &str,
    ) -> Result<Vec<String>, DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;
        let secret = user
            .pending_totp_secret()
            .ok_or_else(|| DomainError::conflict("no two-factor activation is pending"))?
            .to_owned();

        if !self
            .ports
            .totp
            .verify_at(&secret, code, unix_seconds(self.ports.clock.now()))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        user.confirm_totp()?;
        let (plain, hashed) = self.issue_recovery_codes();
        user.set_recovery_codes(hashed);
        self.ports.users.update(&user).await?;

        let draft = context
            .draft(AuditEvent::SecurityTwoFactorEnabled, self.ports.clock.now())
            .with_subject(user_subject(&user))
            .with_properties(json!({ "method": "totp" }));
        self.ports.audit.append(&draft).await?;

        Ok(plain)
    }

    /// Regenerate the recovery codes, requiring a valid code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when 2FA is not active and
    /// [`DomainError::Validation`] for a code that does not verify.
    pub async fn regenerate_recovery_codes(
        &self,
        id: UserId,
        code: &str,
    ) -> Result<Vec<String>, DomainError> {
        let mut user = self.load(id).await?;
        let secret = user
            .totp_secret()
            .ok_or_else(|| DomainError::conflict("two-factor is not active"))?
            .to_owned();

        if !self
            .ports
            .totp
            .verify_at(&secret, code, unix_seconds(self.ports.clock.now()))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        let (plain, hashed) = self.issue_recovery_codes();
        user.set_recovery_codes(hashed);
        self.ports.users.update(&user).await?;

        Ok(plain)
    }

    /// Turn 2FA off, which requires a valid code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Conflict`] when 2FA is not active, and
    /// [`DomainError::Validation`] for a code that does not verify.
    pub async fn deactivate_totp(
        &self,
        actor: impl Into<AuditContext>,
        code: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;
        let secret = user
            .totp_secret()
            .ok_or_else(|| DomainError::conflict("two-factor is not active"))?
            .to_owned();

        if !self
            .ports
            .totp
            .verify_at(&secret, code, unix_seconds(self.ports.clock.now()))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        user.deactivate_totp();
        self.ports.users.update(&user).await?;

        let draft = context
            .draft(
                AuditEvent::SecurityTwoFactorDisabled,
                self.ports.clock.now(),
            )
            .with_subject(user_subject(&user))
            .with_properties(json!({ "method": "totp" }));
        self.ports.audit.append(&draft).await?;

        Ok(())
    }

    /// Enable the emailed-code second factor.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn enable_email_mfa(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;
        let was_enabled = user.email_mfa_enabled();
        user.set_email_mfa(true);
        self.ports.users.update(&user).await?;

        if !was_enabled {
            let draft = context
                .draft(AuditEvent::SecurityTwoFactorEnabled, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_properties(json!({ "method": "email" }));
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Disable the emailed-code second factor with a valid TOTP code, when one
    /// is active.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account and
    /// [`DomainError::Validation`] for a code that does not verify.
    pub async fn disable_email_mfa(
        &self,
        actor: impl Into<AuditContext>,
        code: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;

        if let Some(secret) = user.totp_secret()
            && !self
                .ports
                .totp
                .verify_at(secret, code, unix_seconds(self.ports.clock.now()))
        {
            return Err(DomainError::validation("totp_code", "invalid code"));
        }

        let was_enabled = user.email_mfa_enabled();
        user.set_email_mfa(false);
        self.ports.users.update(&user).await?;

        if was_enabled {
            let draft = context
                .draft(
                    AuditEvent::SecurityTwoFactorDisabled,
                    self.ports.clock.now(),
                )
                .with_subject(user_subject(&user))
                .with_properties(json!({ "method": "email" }));
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Change a password, requiring the current one, and revoke every other
    /// device session.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Validation`] when the current password is wrong or the
    /// new one is blank, and [`DomainError::Forbidden`] for an externally
    /// managed account.
    pub async fn change_password(
        &self,
        actor: impl Into<AuditContext>,
        current: &str,
        replacement: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;

        if !self.ports.hasher.verify(current, user.password_hash()) {
            return Err(DomainError::validation(
                "current_password",
                "does not match",
            ));
        }

        let hash: PasswordHash = self.ports.hasher.hash(replacement)?;
        user.change_password(hash)?;
        self.ports.users.update(&user).await?;
        let revoked = self.ports.sessions.delete_by_user(id).await?;
        self.record_password_changed(&context, &user, "change", revoked)
            .await?;
        self.notify(id, NotificationEvent::PasswordChanged).await;

        Ok(())
    }

    /// Change a password while keeping `keep` as the session that performed the
    /// change.
    ///
    /// # Errors
    ///
    /// Same as [`AuthService::change_password`].
    pub async fn change_password_keeping_session(
        &self,
        actor: impl Into<AuditContext>,
        current: &str,
        replacement: &str,
        keep: Option<SessionId>,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut user = self.load(id).await?;

        if !self.ports.hasher.verify(current, user.password_hash()) {
            return Err(DomainError::validation(
                "current_password",
                "does not match",
            ));
        }

        let hash: PasswordHash = self.ports.hasher.hash(replacement)?;
        user.change_password(hash)?;
        self.ports.users.update(&user).await?;
        let revoked = self.ports.sessions.delete_others(id, keep).await?;
        self.record_password_changed(&context, &user, "change", revoked)
            .await?;
        self.notify(id, NotificationEvent::PasswordChanged).await;

        Ok(())
    }

    /// Set an account's password as an administrator and revoke every device
    /// session.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Validation`] for a blank password, and
    /// [`DomainError::Forbidden`] for an externally managed account.
    pub async fn set_password_as_admin(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
        password: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let mut user = self.load(id).await?;
        let hash: PasswordHash = self.ports.hasher.hash(password)?;
        user.change_password(hash)?;
        self.ports.users.update(&user).await?;
        let revoked = self.ports.sessions.delete_by_user(id).await?;
        self.record_password_changed(&context, &user, "admin_reset", revoked)
            .await?;
        self.notify(id, NotificationEvent::PasswordChanged).await;

        Ok(())
    }

    /// Every account, which only an administrator reads.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_users(&self) -> Result<Vec<User>, DomainError> {
        self.ports.users.list().await
    }

    /// Remove an account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn delete_user(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let user = self.load(id).await?;
        self.ports.users.delete(id).await?;
        let draft = context
            .draft(AuditEvent::UserDeleted, self.ports.clock.now())
            .with_subject(user_subject(&user))
            .with_properties(json!({ "email": user.email().as_str() }));
        self.ports.audit.append(&draft).await?;
        Ok(())
    }

    /// Change the address an account logs in with, as an administrator.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account,
    /// [`DomainError::Validation`] for a malformed address,
    /// [`DomainError::Conflict`] when another account holds it, and
    /// [`DomainError::Forbidden`] for an externally managed account.
    pub async fn change_email_as_admin(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
        email: &str,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let parsed: Email = email.parse()?;
        let mut user = self.load(id).await?;

        if self
            .ports
            .users
            .find_by_email(&parsed)
            .await?
            .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("email already registered"));
        }

        let previous = user.email().as_str().to_owned();
        user.change_email(parsed.clone())?;
        self.ports.users.update(&user).await?;

        let change = FieldChange::diff(
            "email",
            Some(Value::String(previous)),
            Some(Value::String(parsed.as_str().to_owned())),
        );
        if let Some(change) = change {
            let draft = context
                .draft(AuditEvent::UserEmailChanged, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(vec![change]);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Grant or revoke the administrative role flag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn set_admin(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
        is_admin: bool,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let mut user = self.load(id).await?;
        let previous = user.is_admin();
        user.set_admin(is_admin);
        self.ports.users.update(&user).await?;

        let change = FieldChange::diff("is_admin", Some(json!(previous)), Some(json!(is_admin)));
        if let Some(change) = change {
            let draft = context
                .draft(AuditEvent::UserUpdated, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(vec![change]);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Read an account by id, which the HTTP layer needs on every request.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn find_user(&self, id: UserId) -> Result<User, DomainError> {
        self.load(id).await
    }

    /// Look up an account by external identifier, for administrators.
    ///
    /// # Errors
    ///
    /// Propagates storage failures; a missing identifier yields `Ok(None)`.
    pub async fn find_by_external_id(
        &self,
        external_id: &str,
    ) -> Result<Option<User>, DomainError> {
        self.ports.users.find_by_external_id(external_id).await
    }

    /// Set an account's external identity and managed flag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account and
    /// [`DomainError::Conflict`] when another account holds the identifier.
    pub async fn set_external_identity(
        &self,
        actor: impl Into<AuditContext>,
        id: UserId,
        external_id: Option<String>,
        externally_managed: bool,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let mut user = self.load(id).await?;

        if let Some(external) = external_id.as_deref()
            && self
                .ports
                .users
                .find_by_external_id(external)
                .await?
                .is_some_and(|other| other.id() != id)
        {
            return Err(DomainError::conflict("external identifier already in use"));
        }

        let previous_external = user.external_id().map(ToOwned::to_owned);
        let previous_managed = user.externally_managed();
        user.set_external_identity(external_id.clone(), externally_managed);
        self.ports.users.update(&user).await?;

        let mut changes = Vec::new();
        if let Some(change) = FieldChange::diff(
            "external_id",
            previous_external.map(Value::String),
            external_id.map(Value::String),
        ) {
            changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "externally_managed",
            Some(json!(previous_managed)),
            Some(json!(externally_managed)),
        ) {
            changes.push(change);
        }
        if !changes.is_empty() {
            let draft = context
                .draft(AuditEvent::UserUpdated, self.ports.clock.now())
                .with_subject(user_subject(&user))
                .with_changes(changes);
            self.ports.audit.append(&draft).await?;
        }

        Ok(())
    }

    /// Whether an account satisfies the installation's two-factor requirement.
    #[must_use]
    pub fn two_factor_required(
        user: &User,
        is_admin: bool,
        requirement: leaf_kernel::policy::TwoFactorRequirement,
    ) -> bool {
        requirement.covers(is_admin) && user.totp_secret().is_none() && !user.email_mfa_enabled()
    }

    /// Look up an account by email or username.
    ///
    /// # Errors
    ///
    /// Propagates storage failures; a missing identifier yields `Ok(None)`.
    pub async fn find_by_identifier(&self, identifier: &str) -> Result<Option<User>, DomainError> {
        let trimmed = identifier.trim();
        if let Ok(email) = trimmed.parse::<Email>()
            && let Some(user) = self.ports.users.find_by_email(&email).await?
        {
            return Ok(Some(user));
        }

        let Ok(username) = trimmed.parse::<Username>() else {
            return Ok(None);
        };

        self.ports.users.find_by_username(&username).await
    }

    /// Save the LDAP configuration, encrypting a newly supplied bind password.
    ///
    /// An omitted or blank password keeps the stored ciphertext, so changing
    /// the server does not require retyping the bind password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an incomplete configuration and
    /// propagates cipher and storage failures.
    #[expect(
        clippy::too_many_arguments,
        reason = "the LDAP form carries every field in one call"
    )]
    pub async fn save_ldap(
        &self,
        enabled: bool,
        server: String,
        port: u16,
        bind_dn: String,
        bind_password: Option<String>,
        user_search_base: String,
        use_tls: bool,
    ) -> Result<LdapSettings, DomainError> {
        let mut ldap =
            LdapSettings::new(enabled, server, port, bind_dn, user_search_base, use_tls)?;
        let existing = self.ports.settings.load_ldap().await?;
        let ciphertext = match bind_password {
            Some(password) if !password.is_empty() => Some(self.ports.cipher.encrypt(&password)?),
            _ => {
                existing.and_then(|stored| stored.bind_password_ciphertext().map(ToOwned::to_owned))
            }
        };
        ldap.set_bind_password(ciphertext);
        self.ports.settings.save_ldap(&ldap).await?;
        Ok(ldap)
    }

    /// The stored LDAP configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ldap(&self) -> Result<Option<LdapSettings>, DomainError> {
        self.ports.settings.load_ldap().await
    }

    /// Save the login throttling policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when either value is zero and
    /// propagates storage failures.
    pub async fn save_throttle(
        &self,
        max_attempts: u32,
        ban_seconds: u64,
    ) -> Result<LoginThrottle, DomainError> {
        let throttle = LoginThrottle::new(max_attempts, ban_seconds)?;
        self.ports.settings.save_login_throttle(&throttle).await?;
        Ok(throttle)
    }

    /// The stored login throttling policy.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn throttle(&self) -> Result<LoginThrottle, DomainError> {
        self.ports.settings.load_login_throttle().await
    }

    async fn record_credential_failure(&self, input: &LoginInput) -> Result<(), DomainError> {
        let context = AuditContext::anonymous(input.identifier.trim().to_owned())
            .with_client(input.client_ip.clone(), None);
        self.record_login_failure(&context, None, "credentials")
            .await
    }

    async fn record_login_failure(
        &self,
        context: &AuditContext,
        subject: Option<AuditSubject>,
        stage: &'static str,
    ) -> Result<(), DomainError> {
        let mut draft = context
            .draft(AuditEvent::SecurityLoginFailed, self.ports.clock.now())
            .with_outcome(AuditOutcome::Failure)
            .with_properties(json!({ "stage": stage }));
        if let Some(subject) = subject {
            draft = draft.with_subject(subject);
        }
        self.ports.audit.append(&draft).await?;
        Ok(())
    }

    async fn record_password_changed(
        &self,
        context: &AuditContext,
        user: &User,
        via: &'static str,
        sessions_revoked: u64,
    ) -> Result<(), DomainError> {
        let change = FieldChange::new("password", None, None)?;
        let draft = context
            .draft(AuditEvent::SecurityPasswordChanged, self.ports.clock.now())
            .with_subject(user_subject(user))
            .with_changes(vec![change])
            .with_properties(json!({
                "via": via,
                "sessions_revoked": sessions_revoked,
            }));
        self.ports.audit.append(&draft).await?;
        Ok(())
    }

    fn verify_captcha(&self, response: Option<&str>) -> Result<(), DomainError> {
        if self.ports.captcha.is_enabled() && !self.ports.captcha.verify(response) {
            return Err(DomainError::validation("captcha", "invalid captcha"));
        }

        Ok(())
    }

    async fn issue_token(
        &self,
        user_id: UserId,
        kind: TokenKind,
        ttl_minutes: i64,
    ) -> Result<String, DomainError> {
        let secret = self.ports.secrets.secret();
        let digest = self.ports.secrets.digest(&secret);
        let now = self.ports.clock.now();
        let expires_at = now + SignedDuration::from_mins(ttl_minutes);
        let token = AuthToken::new(TokenId::new(), kind, user_id, digest, expires_at, now);

        self.ports.tokens.create(&token).await?;

        Ok(secret)
    }

    async fn issue_email_code(&self, user_id: UserId) -> Result<String, DomainError> {
        let code = self.ports.secrets.code();
        let digest = self.ports.secrets.digest(&code);
        let now = self.ports.clock.now();
        let expires_at = now + SignedDuration::from_mins(CHALLENGE_TTL_MINUTES);
        let token = AuthToken::new(
            TokenId::new(),
            TokenKind::EmailCode,
            user_id,
            digest,
            expires_at,
            now,
        );
        self.ports.tokens.create(&token).await?;

        Ok(code)
    }

    async fn consume_email_code(
        &self,
        user_id: UserId,
        code: &str,
        now: Timestamp,
    ) -> Result<bool, DomainError> {
        let digest = self.ports.secrets.digest(code);
        let Some(mut record) = self.ports.tokens.find_by_hash(&digest).await? else {
            return Ok(false);
        };

        if record.kind() != TokenKind::EmailCode
            || record.user_id() != user_id
            || !record.is_valid(now)
        {
            return Ok(false);
        }

        record.consume(now)?;
        self.ports.tokens.update(&record).await?;
        Ok(true)
    }

    fn issue_recovery_codes(&self) -> (Vec<String>, Vec<String>) {
        let plain: Vec<String> = (0..RECOVERY_CODE_COUNT)
            .map(|_| self.ports.secrets.recovery_code())
            .collect();
        let hashed: Vec<String> = plain
            .iter()
            .map(|code| self.ports.secrets.digest(code))
            .collect();

        (plain, hashed)
    }

    async fn load(&self, id: UserId) -> Result<User, DomainError> {
        self.ports
            .users
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))
    }
}

/// The audit actor for an authenticated account.
fn user_actor(user: &User, auth_method: AuthMethod) -> Actor {
    Actor::user(
        user.id(),
        user.email().as_str(),
        user.is_admin().then_some("admin"),
        auth_method,
    )
}

/// The audit subject naming an account.
fn user_subject(user: &User) -> AuditSubject {
    AuditSubject::user(user.id(), Some(user.email().as_str().to_owned()))
}

/// The changed profile fields between two preference sets.
fn profile_changes(previous: &ProfilePreferences, next: &ProfilePreferences) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    let fields: [(&str, Option<Value>, Option<Value>); 6] = [
        (
            "display_name",
            previous.display_name().map(|value| json!(value)),
            next.display_name().map(|value| json!(value)),
        ),
        (
            "language",
            previous.language().map(|value| json!(value)),
            next.language().map(|value| json!(value)),
        ),
        (
            "timezone",
            previous.timezone().map(|value| json!(value)),
            next.timezone().map(|value| json!(value)),
        ),
        (
            "appearance",
            previous
                .appearance()
                .map(|mode| json!(appearance_label(mode))),
            next.appearance().map(|mode| json!(appearance_label(mode))),
        ),
        (
            "avatar",
            previous.avatar().map(|value| json!(value)),
            next.avatar().map(|value| json!(value)),
        ),
        (
            "customization",
            previous.customization().cloned(),
            next.customization().cloned(),
        ),
    ];
    for (field, previous, next) in fields {
        if let Some(change) = FieldChange::diff(field, previous, next) {
            changes.push(change);
        }
    }
    changes
}

/// The wire label of an appearance mode.
fn appearance_label(mode: AppearanceMode) -> &'static str {
    match mode {
        AppearanceMode::System => "system",
        AppearanceMode::Light => "light",
        AppearanceMode::Dark => "dark",
    }
}

/// Derive a username from an email local part.
fn derive_username(email: &str) -> String {
    let local = email.split('@').next().unwrap_or("user");
    let cleaned: String = local
        .chars()
        .map(|c| {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() || lower == '-' || lower == '_' {
                lower
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        "user".to_owned()
    } else {
        trimmed.chars().take(32).collect()
    }
}

/// The instant the clock reads, in whole seconds.
fn unix_seconds(now: Timestamp) -> u64 {
    u64::try_from(now.as_second()).unwrap_or_default()
}

/// The throttle bucket for an attempt: the identifier and, when known, the
/// client address.
fn throttle_key(input: &LoginInput) -> String {
    let identifier = input.identifier.trim().to_lowercase();
    match input
        .client_ip
        .as_deref()
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
    {
        Some(ip) => format!("{identifier}@{ip}"),
        None => identifier,
    }
}
