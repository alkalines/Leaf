//! LDAP directory authentication over `ldap3`.

use std::sync::Arc;
use std::time::Duration;

use domain_users::{DirectoryAuthenticator, LdapSettings};
use ldap3::{LdapConnAsync, LdapConnSettings, Scope, SearchEntry};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::error::DomainError;

/// Authenticates a user by binding as the configured service account, finding
/// the entry whose `mail` matches, and binding as that entry with the supplied
/// password.
pub struct LdapDirectoryAuthenticator {
    cipher: Arc<dyn SecretCipher>,
}

impl LdapDirectoryAuthenticator {
    /// Build the authenticator over the secret cipher that protects the bind
    /// password.
    #[must_use]
    pub fn new(cipher: Arc<dyn SecretCipher>) -> Self {
        Self { cipher }
    }

    fn url(settings: &LdapSettings) -> String {
        let scheme = if settings.uses_tls() { "ldaps" } else { "ldap" };
        format!("{scheme}://{}:{}", settings.server(), settings.port())
    }

    fn escape_filter(value: &str) -> String {
        let mut escaped = String::with_capacity(value.len());
        for character in value.chars() {
            match character {
                '\\' | '*' | '(' | ')' | '\0' => {
                    use std::fmt::Write as _;
                    let _ = write!(escaped, "\\{:02x}", character as u32);
                }
                other => escaped.push(other),
            }
        }
        escaped
    }
}

#[async_trait::async_trait]
impl DirectoryAuthenticator for LdapDirectoryAuthenticator {
    async fn verify(
        &self,
        settings: &LdapSettings,
        email: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        if password.is_empty() {
            return Err(DomainError::Forbidden);
        }
        let bind_password = match settings.bind_password_ciphertext() {
            Some(ciphertext) => self.cipher.decrypt(ciphertext)?,
            None => String::new(),
        };
        let connection_settings = LdapConnSettings::new().set_conn_timeout(Duration::from_secs(5));
        let (conn, mut ldap) =
            LdapConnAsync::with_settings(connection_settings, &Self::url(settings))
                .await
                .map_err(|error| DomainError::unavailable(format!("ldap: {error}")))?;
        ldap3::drive!(conn);

        let bind = ldap
            .simple_bind(settings.bind_dn(), &bind_password)
            .await
            .map_err(|error| DomainError::unavailable(format!("ldap: {error}")))?;
        if bind.success().is_err() {
            let _ = ldap.unbind().await;
            return Err(DomainError::unavailable("ldap: service bind refused"));
        }

        let escaped = Self::escape_filter(email);
        let filter = format!("(|(mail={escaped})(userPrincipalName={escaped}))");
        let (entries, _result) = ldap
            .search(
                settings.user_search_base(),
                Scope::Subtree,
                &filter,
                vec!["dn", "mail"],
            )
            .await
            .map_err(|error| DomainError::unavailable(format!("ldap: {error}")))?
            .success()
            .map_err(|error| DomainError::unavailable(format!("ldap: {error}")))?;

        let Some(entry) = entries.into_iter().next() else {
            let _ = ldap.unbind().await;
            return Err(DomainError::Forbidden);
        };
        let dn = SearchEntry::construct(entry).dn;

        let user_bind = ldap
            .simple_bind(&dn, password)
            .await
            .map_err(|error| DomainError::unavailable(format!("ldap: {error}")))?;
        let _ = ldap.unbind().await;
        if user_bind.success().is_err() {
            return Err(DomainError::Forbidden);
        }
        Ok(())
    }
}
