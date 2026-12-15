//! The auth use cases, over fakes: registration, login, 2FA, password change.

use std::sync::Arc;

use app_auth::{AuthService, Credentials, TotpProvider as _};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{PasswordHash, User, UserRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;

/// A hasher that stores the password verbatim, so a test can read it back.
///
/// The real one is Argon2; here the point is the service's logic, and a real
/// hash would only make the assertions opaque.
struct PlainHasher;

impl app_auth::PasswordHasher for PlainHasher {
    fn hash(&self, password: &str) -> Result<PasswordHash, DomainError> {
        PasswordHash::from_encoded(format!("plain:{password}"))
    }

    fn verify(&self, password: &str, hash: &PasswordHash) -> bool {
        hash.as_str() == format!("plain:{password}")
    }
}

/// A TOTP provider whose codes are `<secret>:<step>`, so time is visible.
struct CountingTotp;

impl app_auth::TotpProvider for CountingTotp {
    fn generate_secret(&self) -> Result<String, DomainError> {
        Ok("SECRET".to_owned())
    }

    fn code_at(&self, secret: &str, unix_seconds: u64) -> Result<String, DomainError> {
        Ok(format!("{secret}:{}", unix_seconds / 30))
    }

    fn verify_at(&self, secret: &str, code: &str, unix_seconds: u64) -> bool {
        self.code_at(secret, unix_seconds)
            .is_ok_and(|expected| expected == code)
    }

    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError> {
        Ok(format!("otpauth://totp/Leaf:{account}?secret={secret}"))
    }
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FixedClock::new(
        "2026-12-15T10:00:00Z".parse().expect("a valid instant"),
    ))
}

/// The code `CountingTotp` issues at the fixed instant, so tests never guess it.
fn current_code() -> String {
    let at = clock().now();
    CountingTotp
        .code_at(
            "SECRET",
            u64::try_from(at.as_second()).expect("a post-epoch instant"),
        )
        .expect("a code")
}

fn service() -> AuthService {
    AuthService::new(
        Arc::new(InMemoryUserRepository::default()),
        Arc::new(PlainHasher),
        Arc::new(CountingTotp),
        clock(),
    )
}

fn credentials(email: &str, password: &str) -> Credentials {
    Credentials {
        email: email.to_owned(),
        password: password.to_owned(),
        totp_code: None,
    }
}

#[tokio::test]
async fn registration_creates_an_account_whose_password_verifies() {
    let service = service();

    let user = service
        .register("owner@example.com", "correct horse")
        .await
        .expect("a new address");

    assert_eq!(user.email().as_str(), "owner@example.com");
    assert_eq!(user.password_hash().as_str(), "plain:correct horse");
}

#[tokio::test]
async fn the_first_account_is_the_administrator() {
    let service = service();

    let first = service
        .register("first@example.com", "pw")
        .await
        .expect("registers");
    let second = service
        .register("second@example.com", "pw")
        .await
        .expect("registers");

    assert!(first.is_admin());
    assert!(!second.is_admin());
}

#[tokio::test]
async fn a_taken_email_is_a_conflict() {
    let service = service();
    service
        .register("taken@example.com", "pw")
        .await
        .expect("registers");

    let error = service
        .register("taken@example.com", "other")
        .await
        .expect_err("the address is taken");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_malformed_email_is_rejected() {
    let error = service()
        .register("not-an-email", "pw")
        .await
        .expect_err("not an address");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn correct_credentials_log_in() {
    let service = service();
    let registered = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let authenticated = service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("correct credentials");

    assert_eq!(authenticated.user.id(), registered.id());
}

#[tokio::test]
async fn a_wrong_password_and_an_unknown_email_fail_identically() {
    let service = service();
    service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let wrong_password = service
        .login(&credentials("user@example.com", "wrong"))
        .await
        .expect_err("wrong password");
    let unknown_email = service
        .login(&credentials("nobody@example.com", "pw"))
        .await
        .expect_err("unknown address");

    assert_eq!(wrong_password, unknown_email);
    assert!(
        matches!(wrong_password, DomainError::Forbidden),
        "{wrong_password}"
    );
}

#[tokio::test]
async fn two_factor_stays_pending_until_a_code_confirms_it() {
    let service = service();
    let user = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let activation = service
        .begin_totp_activation(user.id())
        .await
        .expect("activation starts");

    assert_eq!(activation.secret, "SECRET");
    assert!(activation.uri.contains("user@example.com"));

    // Still pending: the login needs no code yet.
    service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("no code is needed while activation is pending");

    service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("the code matches the fixed clock");

    let error = service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect_err("2FA is active now");
    assert!(matches!(error, DomainError::Forbidden), "{error}");
}

#[tokio::test]
async fn login_with_two_factor_needs_a_valid_code() {
    let service = service();
    let user = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");

    let mut with_code = credentials("user@example.com", "pw");
    with_code.totp_code = Some(current_code());

    service.login(&with_code).await.expect("the code matches");

    let mut wrong_code = credentials("user@example.com", "pw");
    wrong_code.totp_code = Some("SECRET:0".to_owned());

    let error = service
        .login(&wrong_code)
        .await
        .expect_err("the code is stale");
    assert!(matches!(error, DomainError::Forbidden), "{error}");
}

#[tokio::test]
async fn confirming_with_a_wrong_code_leaves_the_activation_pending() {
    let service = service();
    let user = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");

    let error = service
        .confirm_totp_activation(user.id(), "nope")
        .await
        .expect_err("the code does not verify");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("2FA never became active");
}

#[tokio::test]
async fn deactivation_needs_a_valid_code_and_turns_two_factor_off() {
    let service = service();
    let user = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");

    let error = service
        .deactivate_totp(user.id(), "wrong")
        .await
        .expect_err("a wrong code cannot deactivate");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");

    service
        .deactivate_totp(user.id(), &current_code())
        .await
        .expect("the code matches");

    service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("no code is needed after deactivation");
}

#[tokio::test]
async fn deactivating_inactive_two_factor_is_a_conflict() {
    let service = service();
    let user = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let error = service
        .deactivate_totp(user.id(), "anything")
        .await
        .expect_err("2FA is not active");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_password_change_requires_the_current_password() {
    let service = service();
    let user = service
        .register("user@example.com", "old")
        .await
        .expect("registers");

    let error = service
        .change_password(user.id(), "wrong", "new")
        .await
        .expect_err("the current password is wrong");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");

    service
        .change_password(user.id(), "old", "new")
        .await
        .expect("the current password matches");

    service
        .login(&credentials("user@example.com", "new"))
        .await
        .expect("the new password works");
    service
        .login(&credentials("user@example.com", "old"))
        .await
        .expect_err("the old password no longer works");
}

#[tokio::test]
async fn an_unknown_account_is_not_found() {
    let service = service();
    let unknown = leaf_kernel::id::UserId::new();

    assert!(matches!(
        service
            .begin_totp_activation(unknown)
            .await
            .expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service
            .change_password(unknown, "a", "b")
            .await
            .expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn the_repository_keeps_what_the_service_wrote() {
    let users = Arc::new(InMemoryUserRepository::default());
    let service = AuthService::new(
        users.clone(),
        Arc::new(PlainHasher),
        Arc::new(CountingTotp),
        clock(),
    );

    let registered = service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let stored: User = users
        .find_by_id(registered.id())
        .await
        .expect("the lookup works")
        .expect("the account exists");

    assert_eq!(stored, registered);
}
