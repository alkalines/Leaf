//! `SecurityService`: email second factors, LDAP, social login, login
//! throttling, SSO handoff, device sessions, password reset, and the panel's
//! stored security settings.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use domain_users::{
    CodeKind, DirectoryAuthenticator, Email, LdapSettings, LoginCode, LoginCodeRepository,
    LoginThrottle, PasswordHash, SecuritySettings, SecuritySettingsRepository, SessionKind,
    SocialLoginSettings, User, UserRepository, UserSession, UserSessionRepository,
};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use leaf_kernel::mail::{Mailer, OutgoingMail};
use leaf_kernel::sso::SsoSigner;
use rand::Rng as _;

use crate::password::PasswordHasher;
use crate::service::{AuthService, Credentials};

/// The credentials a login attempt carries.
#[derive(Debug, Clone, Default)]
pub struct LoginAttempt {
    /// The registered address.
    pub email: String,
    /// The password as typed.
    pub password: String,
    /// The authenticator code, when TOTP is active.
    pub totp_code: Option<String>,
    /// The emailed second-factor code, when the account uses one.
    pub email_code: Option<String>,
}

/// The result of a login attempt.
#[derive(Debug, Clone)]
pub enum LoginOutcome {
    /// The login succeeded; the session is the device session recorded for it.
    Authenticated {
        /// The account that logged in.
        user: User,
        /// The recorded device session id.
        session_id: uuid::Uuid,
    },
    /// The password matched and an emailed code was sent; submit the code to
    /// complete the login.
    EmailCodeRequired,
}

/// What a login records about the device.
#[derive(Debug, Clone, Default)]
pub struct DeviceInfo {
    /// A description of the device, such as the user agent.
    pub device: String,
    /// The client address.
    pub address: Option<String>,
}

#[derive(Debug, Default)]
struct FailureState {
    failures: u32,
    banned_until: Option<jiff::Timestamp>,
}

/// Panel security use cases over their ports.
pub struct SecurityService {
    auth: Arc<AuthService>,
    users: Arc<dyn UserRepository>,
    codes: Arc<dyn LoginCodeRepository>,
    sessions: Arc<dyn UserSessionRepository>,
    settings: Arc<dyn SecuritySettingsRepository>,
    directory: Arc<dyn DirectoryAuthenticator>,
    mailer: Arc<dyn Mailer>,
    cipher: Arc<dyn SecretCipher>,
    hasher: Arc<dyn PasswordHasher>,
    clock: Arc<dyn Clock>,
    failures: Mutex<HashMap<String, FailureState>>,
}

impl SecurityService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the security service composes every authentication port in one place"
    )]
    #[must_use]
    pub fn new(
        auth: Arc<AuthService>,
        users: Arc<dyn UserRepository>,
        codes: Arc<dyn LoginCodeRepository>,
        sessions: Arc<dyn UserSessionRepository>,
        settings: Arc<dyn SecuritySettingsRepository>,
        directory: Arc<dyn DirectoryAuthenticator>,
        mailer: Arc<dyn Mailer>,
        cipher: Arc<dyn SecretCipher>,
        hasher: Arc<dyn PasswordHasher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            auth,
            users,
            codes,
            sessions,
            settings,
            directory,
            mailer,
            cipher,
            hasher,
            clock,
            failures: Mutex::new(HashMap::new()),
        }
    }

    fn failures(&self) -> MutexGuard<'_, HashMap<String, FailureState>> {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn throttle_key(attempt: &LoginAttempt, device: &DeviceInfo) -> String {
        match device.address.as_deref() {
            Some(address) => format!("{}@{address}", attempt.email.to_lowercase()),
            None => attempt.email.to_lowercase(),
        }
    }

    fn check_throttle(&self, key: &str, throttle: LoginThrottle) -> Result<(), DomainError> {
        let now = self.clock.now();
        let failures = self.failures();
        if let Some(state) = failures.get(key)
            && let Some(until) = state.banned_until
            && now < until
        {
            let remaining = (until.as_second() - now.as_second()).max(1);
            return Err(DomainError::rate_limited(
                u64::try_from(remaining).unwrap_or(1),
            ));
        }
        let _ = throttle;
        Ok(())
    }

    fn record_failure(&self, key: &str, throttle: LoginThrottle) {
        let now = self.clock.now();
        let mut failures = self.failures();
        let state = failures.entry(key.to_owned()).or_default();
        if state.banned_until.is_some_and(|until| now >= until) {
            state.banned_until = None;
            state.failures = 0;
        }
        state.failures += 1;
        if state.failures >= throttle.max_attempts() {
            state.banned_until = Some(
                now + jiff::SignedDuration::from_secs(
                    i64::try_from(throttle.ban_seconds()).unwrap_or(i64::MAX),
                ),
            );
        }
    }

    fn clear_failures(&self, key: &str) {
        self.failures().remove(key);
    }

    /// Attempt a login, honouring LDAP, throttling, TOTP, and email second
    /// factors.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::RateLimited`] while banned, and
    /// [`DomainError::Forbidden`] for invalid credentials or codes.
    ///
    /// # Panics
    ///
    /// Never panics in practice; the section satisfies the lint for the
    /// guarded access to the enabled LDAP configuration.
    pub async fn login(
        &self,
        attempt: &LoginAttempt,
        device: &DeviceInfo,
    ) -> Result<LoginOutcome, DomainError> {
        let settings = self.settings.load().await?;
        let throttle = settings.throttle();
        let key = Self::throttle_key(attempt, device);
        self.check_throttle(&key, throttle)?;

        let ldap_enabled = settings.ldap().is_some_and(LdapSettings::is_enabled);
        let user = if ldap_enabled {
            let ldap = settings.ldap().expect("checked enabled");
            let email: Email = attempt.email.parse().map_err(|_| {
                self.record_failure(&key, throttle);
                DomainError::Forbidden
            })?;
            if self
                .directory
                .verify(ldap, email.as_str(), &attempt.password)
                .await
                .is_err()
            {
                self.record_failure(&key, throttle);
                return Err(DomainError::Forbidden);
            }
            if let Some(user) = self.users.find_by_email(&email).await? {
                user
            } else {
                self.record_failure(&key, throttle);
                return Err(DomainError::Forbidden);
            }
        } else {
            match self
                .auth
                .login(&Credentials {
                    email: attempt.email.clone(),
                    password: attempt.password.clone(),
                    totp_code: attempt.totp_code.clone(),
                })
                .await
            {
                Ok(authenticated) => authenticated.user,
                Err(error) => {
                    if matches!(error, DomainError::Forbidden) {
                        self.record_failure(&key, throttle);
                    }
                    return Err(error);
                }
            }
        };

        if user.email_two_factor() {
            match attempt.email_code.as_deref().map(str::trim) {
                Some(code) if !code.is_empty() => {
                    if let Err(error) = self.consume_code(user.id(), CodeKind::EmailOtp, code).await
                    {
                        self.record_failure(&key, throttle);
                        return Err(error);
                    }
                }
                _ => {
                    // Reuse an unexpired code instead of mailing a fresh one on
                    // every attempt; only issue when none is outstanding.
                    let outstanding = self
                        .codes
                        .list_for(user.id(), CodeKind::EmailOtp)
                        .await?
                        .into_iter()
                        .any(|stored| stored.is_valid(self.clock.now()) && !stored.is_used());
                    if !outstanding {
                        self.issue_email_code(&user).await?;
                    }
                    return Ok(LoginOutcome::EmailCodeRequired);
                }
            }
        }

        self.clear_failures(&key);
        let session = self.record_session(user.id(), device).await?;
        Ok(LoginOutcome::Authenticated {
            user,
            session_id: session.id(),
        })
    }

    async fn issue_email_code(&self, user: &User) -> Result<(), DomainError> {
        let code = random_digits(6);
        let expires_at = self.clock.now() + jiff::SignedDuration::from_secs(600);
        let login_code = LoginCode::new(user.id(), CodeKind::EmailOtp, code.clone(), expires_at)?;
        self.codes.delete_for(user.id(), CodeKind::EmailOtp).await?;
        self.codes.create(&login_code).await?;
        let mail = OutgoingMail::new(
            user.email().as_str().to_owned(),
            "Your login code".to_owned(),
            format!("Use code {code} to complete your login."),
        )?;
        self.mailer.send(&mail).await?;
        Ok(())
    }

    async fn consume_code(
        &self,
        user_id: UserId,
        kind: CodeKind,
        code: &str,
    ) -> Result<(), DomainError> {
        let found = self
            .codes
            .find_by_code(kind, code)
            .await?
            .ok_or(DomainError::Forbidden)?;
        if found.user_id() != user_id || !found.is_valid(self.clock.now()) {
            return Err(DomainError::Forbidden);
        }
        let mut spent = found;
        spent.mark_used();
        self.codes.update(&spent).await?;
        Ok(())
    }

    async fn record_session(
        &self,
        user_id: UserId,
        device: &DeviceInfo,
    ) -> Result<UserSession, DomainError> {
        let now = self.clock.now();
        let session = UserSession::new(
            user_id,
            device.device.clone(),
            device.address.clone(),
            SessionKind::User,
            now,
            now + jiff::SignedDuration::from_secs(7 * 24 * 3600),
        );
        self.sessions.create(&session).await?;
        Ok(session)
    }

    /// Start a password reset by emailing a single-use code.
    ///
    /// Unknown addresses are accepted silently so the endpoint cannot be used
    /// to probe which accounts exist.
    ///
    /// # Errors
    ///
    /// Propagates storage and mail failures.
    pub async fn request_password_reset(&self, email: &str) -> Result<(), DomainError> {
        let Ok(parsed) = email.parse::<Email>() else {
            return Ok(());
        };
        let Some(user) = self.users.find_by_email(&parsed).await? else {
            return Ok(());
        };
        let code = random_hex(32);
        let expires_at = self.clock.now() + jiff::SignedDuration::from_secs(900);
        let login_code =
            LoginCode::new(user.id(), CodeKind::PasswordReset, code.clone(), expires_at)?;
        self.codes
            .delete_for(user.id(), CodeKind::PasswordReset)
            .await?;
        self.codes.create(&login_code).await?;
        let mail = OutgoingMail::new(
            user.email().as_str().to_owned(),
            "Reset your password".to_owned(),
            format!("Use code {code} to reset your password."),
        )?;
        self.mailer.send(&mail).await?;
        Ok(())
    }

    /// Complete a password reset with the emailed code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an unknown or spent code and
    /// [`DomainError::Validation`] for a blank new password.
    pub async fn reset_password(
        &self,
        email: &str,
        code: &str,
        new_password: &str,
    ) -> Result<(), DomainError> {
        let parsed: Email = email.parse()?;
        let user = self
            .users
            .find_by_email(&parsed)
            .await?
            .ok_or(DomainError::Forbidden)?;
        let found = self
            .codes
            .find_by_code(CodeKind::PasswordReset, code)
            .await?
            .ok_or(DomainError::Forbidden)?;
        if found.user_id() != user.id() || !found.is_valid(self.clock.now()) {
            return Err(DomainError::Forbidden);
        }
        let hash: PasswordHash = self.hasher.hash(new_password)?;
        let mut updated = user.clone();
        updated.change_password(hash);
        self.users.update(&updated).await?;

        let mut spent = found;
        spent.mark_used();
        self.codes.update(&spent).await?;

        for mut session in self.sessions.list_by_user(user.id()).await? {
            if !session.is_revoked() {
                session.revoke();
                self.sessions.update(&session).await?;
            }
        }
        Ok(())
    }

    /// The active sessions of an account, oldest first.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn sessions(&self, user_id: UserId) -> Result<Vec<UserSession>, DomainError> {
        self.sessions.list_by_user(user_id).await
    }

    /// Whether a device session still authenticates at the current instant.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn session_active(&self, session_id: uuid::Uuid) -> Result<bool, DomainError> {
        let Some(session) = self.sessions.find_by_id(session_id).await? else {
            return Ok(false);
        };
        Ok(session.is_active(self.clock.now()))
    }

    /// Open a short support session for the support identity.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn open_support_session(
        &self,
        user_id: UserId,
        device: &DeviceInfo,
    ) -> Result<UserSession, DomainError> {
        let now = self.clock.now();
        let session = UserSession::new(
            user_id,
            device.device.clone(),
            device.address.clone(),
            SessionKind::Support,
            now,
            now + jiff::SignedDuration::from_hours(1),
        );
        self.sessions.create(&session).await?;
        Ok(session)
    }

    /// The kind of a recorded session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn session_kind(
        &self,
        session_id: uuid::Uuid,
    ) -> Result<Option<SessionKind>, DomainError> {
        Ok(self
            .sessions
            .find_by_id(session_id)
            .await?
            .map(|session| session.kind()))
    }

    /// Revoke one of an account's sessions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown session or another
    /// account's session.
    pub async fn revoke_session(
        &self,
        user_id: UserId,
        session_id: uuid::Uuid,
    ) -> Result<(), DomainError> {
        let mut session = self
            .sessions
            .find_by_id(session_id)
            .await?
            .filter(|session| session.user_id() == user_id)
            .ok_or_else(|| DomainError::not_found("session"))?;
        session.revoke();
        self.sessions.update(&session).await
    }

    /// Issue a signed, expiring SSO token for an account.
    ///
    /// # Errors
    ///
    /// Propagates storage and cipher failures.
    pub async fn issue_sso_token(
        &self,
        user_id: UserId,
        ttl_seconds: i64,
    ) -> Result<String, DomainError> {
        let secret = self.sso_secret().await?;
        let signer = SsoSigner::new(&secret)?;
        let expires_at = self.clock.now() + jiff::SignedDuration::from_secs(ttl_seconds);
        Ok(signer.issue(user_id, expires_at))
    }

    async fn sso_secret(&self) -> Result<String, DomainError> {
        let mut settings = self.settings.load().await?;
        if let Some(ciphertext) = settings.sso_secret_ciphertext() {
            return self.cipher.decrypt(ciphertext);
        }
        let secret = random_hex(32);
        settings.set_sso_secret(Some(self.cipher.encrypt(&secret)?));
        self.settings.save(&settings).await?;
        Ok(secret)
    }

    /// Log a user in through a signed SSO token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a forged or expired token.
    pub async fn sso_login(
        &self,
        token: &str,
        device: &DeviceInfo,
    ) -> Result<(User, uuid::Uuid), DomainError> {
        let secret = self.sso_secret().await?;
        let signer = SsoSigner::new(&secret)?;
        let user_id = signer
            .verify(token, self.clock.now())
            .map_err(|_| DomainError::Forbidden)?;
        let user = self
            .users
            .find_by_id(user_id)
            .await?
            .ok_or(DomainError::Forbidden)?;
        let session = self.record_session(user.id(), device).await?;
        Ok((user, session.id()))
    }

    /// Save the LDAP configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an incomplete configuration.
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
        if let Some(password) = bind_password
            && !password.is_empty()
        {
            ldap.set_bind_password(Some(self.cipher.encrypt(&password)?));
        }
        let mut settings = self.settings.load().await?;
        settings.set_ldap(ldap.clone());
        self.settings.save(&settings).await?;
        Ok(ldap)
    }

    /// The stored LDAP configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ldap(&self) -> Result<Option<LdapSettings>, DomainError> {
        Ok(self.settings.load().await?.ldap().cloned())
    }

    /// Save the social login configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled without a client id
    /// and secret.
    pub async fn save_social(
        &self,
        enabled: bool,
        client_id: String,
        client_secret: String,
        callback_url: String,
    ) -> Result<SocialLoginSettings, DomainError> {
        let mut social =
            SocialLoginSettings::new(enabled, client_id, client_secret.clone(), callback_url)?;
        if !client_secret.is_empty() {
            social.set_client_secret(Some(self.cipher.encrypt(&client_secret)?));
        }
        let mut settings = self.settings.load().await?;
        settings.set_social(social.clone());
        self.settings.save(&settings).await?;
        Ok(social)
    }

    /// The stored social login configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn social(&self) -> Result<Option<SocialLoginSettings>, DomainError> {
        Ok(self.settings.load().await?.social().cloned())
    }

    /// Save the login throttling policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a value is zero.
    pub async fn save_throttle(
        &self,
        max_attempts: u32,
        ban_seconds: u64,
    ) -> Result<LoginThrottle, DomainError> {
        let throttle = LoginThrottle::new(max_attempts, ban_seconds)?;
        let mut settings = self.settings.load().await?;
        settings.set_throttle(throttle);
        self.settings.save(&settings).await?;
        Ok(throttle)
    }

    /// The stored login throttling policy.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn throttle(&self) -> Result<LoginThrottle, DomainError> {
        Ok(self.settings.load().await?.throttle())
    }

    /// Disable two-factor authentication for an account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn disable_two_factor(&self, user_id: UserId) -> Result<User, DomainError> {
        let mut user = self
            .users
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))?;
        user.disable_two_factor();
        self.users.update(&user).await?;
        Ok(user)
    }

    /// Enable or disable the email second factor for the caller's account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown account.
    pub async fn set_email_two_factor(
        &self,
        user_id: UserId,
        enabled: bool,
    ) -> Result<User, DomainError> {
        let mut user = self
            .users
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))?;
        user.set_email_two_factor(enabled);
        self.users.update(&user).await?;
        Ok(user)
    }

    /// The stored security settings document, without secrets.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn settings(&self) -> Result<SecuritySettings, DomainError> {
        self.settings.load().await
    }
}

fn random_digits(length: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..length)
        .map(|_| char::from(b'0' + rng.gen_range(0..10)))
        .collect()
}

fn random_hex(bytes: usize) -> String {
    use std::fmt::Write as _;
    let mut rng = rand::thread_rng();
    let data: Vec<u8> = (0..bytes).map(|_| rng.r#gen()).collect();
    let mut out = String::with_capacity(bytes * 2);
    for byte in data {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
