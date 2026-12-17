//! Directory authentication and login-security configuration: LDAP settings,
//! login throttling, and the ports that store and enforce them.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The LDAP directory configuration.
///
/// The bind password is stored only as ciphertext; the cipher lives in the
/// adapter so this value object never sees plaintext after it is saved.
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
    /// Returns [`DomainError::Validation`] when the port is not 389 or 636,
    /// when secure LDAP is paired with a non-secure port, or when enabled with
    /// a blank server, bind distinguished name, or user search base.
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

    /// The encrypted bind password, when one is stored.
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

/// Login throttling policy: failed attempts allowed before a ban and how long
/// the ban lasts.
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

/// Verifies directory credentials against an LDAP server.
#[async_trait]
pub trait DirectoryAuthenticator: Send + Sync {
    /// Authenticate an account by email and password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for invalid credentials or a disabled
    /// directory and [`DomainError::Unavailable`] when the directory is
    /// unreachable.
    async fn verify(
        &self,
        settings: &LdapSettings,
        email: &str,
        password: &str,
    ) -> Result<(), DomainError>;
}

/// Storage for the auth-security configuration: the LDAP directory settings
/// and the login throttling policy.
///
/// These are separate keys in the installation settings store rather than a
/// single security document, so each can evolve without rewriting the other.
#[async_trait]
pub trait AuthSettingsRepository: Send + Sync {
    /// Load the LDAP configuration, when one has been saved.
    async fn load_ldap(&self) -> Result<Option<LdapSettings>, DomainError>;

    /// Store the LDAP configuration.
    async fn save_ldap(&self, settings: &LdapSettings) -> Result<(), DomainError>;

    /// Load the login throttling policy, defaulting when none is stored.
    async fn load_login_throttle(&self) -> Result<LoginThrottle, DomainError>;

    /// Store the login throttling policy.
    async fn save_login_throttle(&self, throttle: &LoginThrottle) -> Result<(), DomainError>;
}

/// Run the [`AuthSettingsRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_settings_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn AuthSettingsRepository>>,
{
    let repository = build().await;
    assert_eq!(repository.load_ldap().await.expect("loads"), None);
    assert_eq!(
        repository.load_login_throttle().await.expect("loads"),
        LoginThrottle::default()
    );

    let mut ldap = LdapSettings::new(
        true,
        "ldap.example.com".to_owned(),
        636,
        "cn=admin,dc=example,dc=com".to_owned(),
        "ou=people,dc=example,dc=com".to_owned(),
        true,
    )
    .expect("a valid LDAP configuration");
    ldap.set_bind_password(Some("ciphertext".to_owned()));
    repository.save_ldap(&ldap).await.expect("saves LDAP");
    assert_eq!(
        repository.load_ldap().await.expect("loads"),
        Some(ldap.clone())
    );

    let throttle = LoginThrottle::new(3, 120).expect("a valid throttle");
    repository
        .save_login_throttle(&throttle)
        .await
        .expect("saves throttle");
    assert_eq!(
        repository.load_login_throttle().await.expect("loads"),
        throttle
    );
}
