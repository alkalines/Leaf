//! Directory authentication and auth-settings rules: LDAP configuration,
//! login throttling, and the settings repository contract.

use std::sync::Arc;

use domain_users::{
    AuthSettingsRepository, DirectoryAuthenticator, LdapSettings, LoginThrottle,
    directory::run_settings_contract, fakes::InMemoryAuthSettingsRepository,
    fakes::InMemoryDirectoryAuthenticator,
};
use leaf_kernel::error::DomainError;

fn valid_ldap(enabled: bool) -> LdapSettings {
    LdapSettings::new(
        enabled,
        "ldap.example.com".to_owned(),
        636,
        "cn=admin,dc=example,dc=com".to_owned(),
        "ou=people,dc=example,dc=com".to_owned(),
        true,
    )
    .expect("a valid LDAP configuration")
}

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

    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "server",
                ..
            }
        ),
        "{error}"
    );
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

    assert!(
        matches!(error, DomainError::Validation { field: "port", .. }),
        "{error}"
    );
}

#[test]
fn secure_ldap_requires_port_636() {
    let error = LdapSettings::new(
        false,
        "ldap.example".to_owned(),
        389,
        String::new(),
        String::new(),
        true,
    )
    .expect_err("ldaps uses 636");

    assert!(
        matches!(error, DomainError::Validation { field: "port", .. }),
        "{error}"
    );
}

#[test]
fn ldap_stores_an_encrypted_bind_password() {
    let mut settings = valid_ldap(true);

    settings.set_bind_password(Some("ciphertext".to_owned()));

    assert_eq!(settings.bind_password_ciphertext(), Some("ciphertext"));
    assert!(settings.is_enabled());
    assert!(settings.uses_tls());
}

#[test]
fn a_zero_throttle_is_rejected() {
    assert!(LoginThrottle::new(0, 60).is_err());
    assert!(LoginThrottle::new(5, 0).is_err());
    assert_eq!(LoginThrottle::default().max_attempts(), 5);
    assert_eq!(LoginThrottle::default().ban_seconds(), 900);
}

#[tokio::test]
async fn in_memory_directory_accepts_only_the_configured_password_when_enabled() {
    let directory = InMemoryDirectoryAuthenticator::default();
    directory.accept_password(Some("directory-pw".to_owned()));

    let enabled = valid_ldap(true);
    directory
        .verify(&enabled, "user@example.com", "directory-pw")
        .await
        .expect("matching password");
    assert_eq!(
        directory
            .verify(&enabled, "user@example.com", "wrong")
            .await
            .expect_err("wrong password"),
        DomainError::Forbidden
    );

    let disabled = valid_ldap(false);
    assert_eq!(
        directory
            .verify(&disabled, "user@example.com", "directory-pw")
            .await
            .expect_err("disabled directory refuses"),
        DomainError::Forbidden
    );
}

#[tokio::test]
async fn in_memory_auth_settings_honours_the_contract() {
    run_settings_contract(|| async {
        let repository: Arc<dyn AuthSettingsRepository> =
            Arc::new(InMemoryAuthSettingsRepository::default());
        repository
    })
    .await;
}

#[tokio::test]
async fn in_memory_auth_settings_defaults_to_no_ldap_and_default_throttle() {
    let repository = InMemoryAuthSettingsRepository::default();

    assert_eq!(repository.load_ldap().await.expect("loads"), None);
    assert_eq!(
        repository.load_login_throttle().await.expect("loads"),
        LoginThrottle::default()
    );
}
