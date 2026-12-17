//! Panel security configuration: LDAP, social login, login throttling, and SSL
//! certificates.

#[cfg(feature = "fakes")]
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The LDAP directory configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LdapSettings {
    enabled: bool,
    server: String,
    port: u16,
    bind_dn: String,
    bind_password_ciphertext: Option<String>,
    user_search_base: String,
    use_tls: bool,
}

impl LdapSettings {
    /// Build an LDAP configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled with an incomplete
    /// configuration, or with a port other than 389 or 636.
    pub fn new(
        enabled: bool,
        server: String,
        port: u16,
        bind_dn: String,
        user_search_base: String,
        use_tls: bool,
    ) -> Result<Self, DomainError> {
        if port != 389 && port != 636 {
            return Err(DomainError::validation("port", "must be 389 or 636"));
        }
        if use_tls && port != 636 {
            return Err(DomainError::validation("port", "secure LDAP uses 636"));
        }
        if enabled {
            if server.trim().is_empty() {
                return Err(DomainError::validation("server", "blank"));
            }
            if bind_dn.trim().is_empty() {
                return Err(DomainError::validation("bind_dn", "blank"));
            }
            if user_search_base.trim().is_empty() {
                return Err(DomainError::validation("user_search_base", "blank"));
            }
        }
        Ok(Self {
            enabled,
            server,
            port,
            bind_dn,
            bind_password_ciphertext: None,
            user_search_base,
            use_tls,
        })
    }

    /// Whether LDAP authentication is enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The server address.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The server port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The bind distinguished name.
    #[must_use]
    pub fn bind_dn(&self) -> &str {
        &self.bind_dn
    }

    /// The encrypted bind password.
    #[must_use]
    pub fn bind_password_ciphertext(&self) -> Option<&str> {
        self.bind_password_ciphertext.as_deref()
    }

    /// The user search base.
    #[must_use]
    pub fn user_search_base(&self) -> &str {
        &self.user_search_base
    }

    /// Whether LDAPS is used.
    #[must_use]
    pub fn uses_tls(&self) -> bool {
        self.use_tls
    }

    /// Store the encrypted bind password.
    pub fn set_bind_password(&mut self, ciphertext: Option<String>) {
        self.bind_password_ciphertext = ciphertext;
    }
}

/// The social login provider configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialLoginSettings {
    enabled: bool,
    client_id: String,
    client_secret_ciphertext: Option<String>,
    callback_url: String,
}

impl SocialLoginSettings {
    /// Build a social login configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled without a client id,
    /// client secret, or callback URL.
    pub fn new(
        enabled: bool,
        client_id: String,
        client_secret: String,
        callback_url: String,
    ) -> Result<Self, DomainError> {
        if enabled {
            if client_id.trim().is_empty() {
                return Err(DomainError::validation("client_id", "blank"));
            }
            if client_secret.trim().is_empty() {
                return Err(DomainError::validation("client_secret", "blank"));
            }
            if callback_url.trim().is_empty() {
                return Err(DomainError::validation("callback_url", "blank"));
            }
        }
        Ok(Self {
            enabled,
            client_id,
            client_secret_ciphertext: Some(client_secret),
            callback_url,
        })
    }

    /// Whether the provider is offered on the login screen.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The OAuth client id.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The encrypted client secret.
    #[must_use]
    pub fn client_secret_ciphertext(&self) -> Option<&str> {
        self.client_secret_ciphertext.as_deref()
    }

    /// The callback URL.
    #[must_use]
    pub fn callback_url(&self) -> &str {
        &self.callback_url
    }

    /// Store the encrypted client secret.
    pub fn set_client_secret(&mut self, ciphertext: Option<String>) {
        self.client_secret_ciphertext = ciphertext;
    }

    /// Whether a client secret is stored.
    #[must_use]
    pub fn has_client_secret(&self) -> bool {
        self.client_secret_ciphertext.is_some()
    }
}

/// Login throttling policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginThrottle {
    max_attempts: u32,
    ban_seconds: u64,
}

impl Default for LoginThrottle {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            ban_seconds: 900,
        }
    }
}

impl LoginThrottle {
    /// Build a throttle policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when either value is zero.
    pub fn new(max_attempts: u32, ban_seconds: u64) -> Result<Self, DomainError> {
        if max_attempts == 0 {
            return Err(DomainError::validation("max_attempts", "must be positive"));
        }
        if ban_seconds == 0 {
            return Err(DomainError::validation("ban_seconds", "must be positive"));
        }
        Ok(Self {
            max_attempts,
            ban_seconds,
        })
    }

    /// The failed-attempt limit before a ban.
    #[must_use]
    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    /// The ban duration in seconds.
    #[must_use]
    pub fn ban_seconds(&self) -> u64 {
        self.ban_seconds
    }
}

/// An issued SSL certificate for the panel; the private key stays encrypted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCertificate {
    domain: String,
    certificate_pem: String,
    private_key_ciphertext: String,
    issuer: String,
    expires_at: jiff::Timestamp,
    self_signed: bool,
}

impl PanelCertificate {
    /// Build a certificate record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub fn new(
        domain: String,
        certificate_pem: String,
        private_key_ciphertext: String,
        issuer: String,
        expires_at: jiff::Timestamp,
        self_signed: bool,
    ) -> Result<Self, DomainError> {
        if domain.trim().is_empty() {
            return Err(DomainError::validation("domain", "blank"));
        }
        if certificate_pem.trim().is_empty() {
            return Err(DomainError::validation("certificate_pem", "blank"));
        }
        if private_key_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("private_key", "blank"));
        }
        Ok(Self {
            domain,
            certificate_pem,
            private_key_ciphertext,
            issuer,
            expires_at,
            self_signed,
        })
    }

    /// The domain the certificate covers.
    #[must_use]
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The certificate PEM.
    #[must_use]
    pub fn certificate_pem(&self) -> &str {
        &self.certificate_pem
    }

    /// The encrypted private key; never returned by reads.
    #[must_use]
    pub fn private_key_ciphertext(&self) -> &str {
        &self.private_key_ciphertext
    }

    /// The issuer name.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The expiry instant.
    #[must_use]
    pub fn expires_at(&self) -> jiff::Timestamp {
        self.expires_at
    }

    /// Whether the certificate was self-signed.
    #[must_use]
    pub fn is_self_signed(&self) -> bool {
        self.self_signed
    }
}

/// The panel's stored security configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SecuritySettings {
    ldap: Option<LdapSettings>,
    social: Option<SocialLoginSettings>,
    throttle: LoginThrottle,
    certificate: Option<PanelCertificate>,
    sso_secret: Option<String>,
}

impl SecuritySettings {
    /// The LDAP configuration.
    #[must_use]
    pub fn ldap(&self) -> Option<&LdapSettings> {
        self.ldap.as_ref()
    }

    /// Replace the LDAP configuration.
    pub fn set_ldap(&mut self, ldap: LdapSettings) {
        self.ldap = Some(ldap);
    }

    /// The social login configuration.
    #[must_use]
    pub fn social(&self) -> Option<&SocialLoginSettings> {
        self.social.as_ref()
    }

    /// Replace the social login configuration.
    pub fn set_social(&mut self, social: SocialLoginSettings) {
        self.social = Some(social);
    }

    /// The login throttle policy.
    #[must_use]
    pub fn throttle(&self) -> LoginThrottle {
        self.throttle
    }

    /// Replace the login throttle policy.
    pub fn set_throttle(&mut self, throttle: LoginThrottle) {
        self.throttle = throttle;
    }

    /// The installed panel certificate.
    #[must_use]
    pub fn certificate(&self) -> Option<&PanelCertificate> {
        self.certificate.as_ref()
    }

    /// Replace the panel certificate.
    pub fn set_certificate(&mut self, certificate: PanelCertificate) {
        self.certificate = Some(certificate);
    }

    /// The encrypted SSO signing secret.
    #[must_use]
    pub fn sso_secret_ciphertext(&self) -> Option<&str> {
        self.sso_secret.as_deref()
    }

    /// Store the encrypted SSO signing secret.
    pub fn set_sso_secret(&mut self, ciphertext: Option<String>) {
        self.sso_secret = ciphertext;
    }
}

/// Storage for the panel security configuration.
#[async_trait]
pub trait SecuritySettingsRepository: Send + Sync {
    /// Load the configuration.
    async fn load(&self) -> Result<SecuritySettings, DomainError>;

    /// Store the configuration.
    async fn save(&self, settings: &SecuritySettings) -> Result<(), DomainError>;
}

/// In-memory security configuration storage.
#[derive(Debug, Default)]
pub struct InMemorySecuritySettingsRepository {
    settings: Mutex<SecuritySettings>,
}

impl InMemorySecuritySettingsRepository {
    fn lock(&self) -> MutexGuard<'_, SecuritySettings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl SecuritySettingsRepository for InMemorySecuritySettingsRepository {
    async fn load(&self) -> Result<SecuritySettings, DomainError> {
        Ok(self.lock().clone())
    }

    async fn save(&self, settings: &SecuritySettings) -> Result<(), DomainError> {
        *self.lock() = settings.clone();
        Ok(())
    }
}

/// Verifies directory credentials against an LDAP server.
#[async_trait]
pub trait DirectoryAuthenticator: Send + Sync {
    /// Authenticate an account by email and password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for invalid credentials and
    /// [`DomainError::Unavailable`] when the directory is unreachable.
    async fn verify(
        &self,
        settings: &LdapSettings,
        email: &str,
        password: &str,
    ) -> Result<(), DomainError>;
}

/// An in-memory directory authenticator that accepts a fixed password.
#[cfg(feature = "fakes")]
#[derive(Debug, Default)]
pub struct InMemoryDirectoryAuthenticator {
    expected: Mutex<Option<String>>,
}

#[cfg(feature = "fakes")]
impl InMemoryDirectoryAuthenticator {
    /// Accept credentials whose password equals `password`.
    pub fn accept_password(&self, password: Option<String>) {
        *self.expected.lock().unwrap_or_else(PoisonError::into_inner) = password;
    }
}

#[cfg(feature = "fakes")]
#[async_trait]
impl DirectoryAuthenticator for InMemoryDirectoryAuthenticator {
    async fn verify(
        &self,
        settings: &LdapSettings,
        _email: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        if !settings.is_enabled() {
            return Err(DomainError::Forbidden);
        }
        match self
            .expected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
        {
            Some(expected) if expected == password => Ok(()),
            _ => Err(DomainError::Forbidden),
        }
    }
}

/// A shared in-memory security settings repository.
#[cfg(feature = "fakes")]
#[must_use]
pub fn in_memory_security_settings() -> Arc<dyn SecuritySettingsRepository> {
    Arc::new(InMemorySecuritySettingsRepository::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_ldap_configuration_is_rejected() {
        let error = LdapSettings::new(
            true,
            String::new(),
            389,
            "cn=admin".to_owned(),
            "dc=example".to_owned(),
            false,
        )
        .expect_err("a server is required");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn ldap_rejects_an_unknown_port() {
        let error = LdapSettings::new(
            false,
            "ldap.example".to_owned(),
            4000,
            String::new(),
            String::new(),
            false,
        )
        .expect_err("ports are 389 or 636");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn incomplete_social_login_is_rejected() {
        let error = SocialLoginSettings::new(
            true,
            "client".to_owned(),
            String::new(),
            "https://panel.test/callback".to_owned(),
        )
        .expect_err("a secret is required");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn a_zero_throttle_is_rejected() {
        assert!(LoginThrottle::new(0, 60).is_err());
        assert!(LoginThrottle::new(5, 0).is_err());
    }
}
