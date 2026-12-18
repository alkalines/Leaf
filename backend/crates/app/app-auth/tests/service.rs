//! The auth use cases, over fakes: registration, login, 2FA, recovery codes,
//! password reset, email verification and change, and profile changes.

use std::sync::Arc;

use async_trait::async_trait;
use domain_platform::ports::InMemoryEmailTemplateRepository;

use app_auth::{
    AuthPorts, AuthService, CaptchaVerifier, ChallengeMethod, ChallengeVerification,
    EmailChangeLog, InMemoryEmailChangeLog, LoginInput, LoginOutcome, Mailer, PasswordHasher,
    RegisterInput, SecretGenerator, TotpProvider,
};
use domain_notifications::NotificationKind;
use domain_notifications::fakes::InMemoryNotificationSettings;
use domain_sessions::SessionRepository;
use domain_sessions::fakes::InMemorySessionRepository;
use domain_users::UserRepository;
use domain_users::fakes::{
    InMemoryAuthSettingsRepository, InMemoryDirectoryAuthenticator, InMemoryTokenRepository,
    InMemoryUserRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, ReverseCipher};

struct PlainHasher;

impl PasswordHasher for PlainHasher {
    fn hash(&self, password: &str) -> Result<domain_users::PasswordHash, DomainError> {
        domain_users::PasswordHash::from_encoded(format!("plain:{password}"))
    }

    fn verify(&self, password: &str, hash: &domain_users::PasswordHash) -> bool {
        hash.as_str() == format!("plain:{password}")
    }
}

struct CountingTotp;

impl TotpProvider for CountingTotp {
    fn generate_secret(&self) -> Result<String, DomainError> {
        Ok("SECRET".to_owned())
    }

    fn code_at(&self, secret: &str, unix_seconds: u64) -> Result<String, DomainError> {
        Ok(format!("{secret}:{}", unix_seconds / 30))
    }

    fn verify_at(&self, secret: &str, code: &str, unix_seconds: u64) -> bool {
        code == format!("{secret}:{}", unix_seconds / 30)
    }

    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError> {
        Ok(format!("otpauth://totp/leaf:{account}?secret={secret}"))
    }
}

struct CountingSecrets;

impl SecretGenerator for CountingSecrets {
    fn secret(&self) -> String {
        "secret-value".to_owned()
    }

    fn code(&self) -> String {
        "123456".to_owned()
    }

    fn recovery_code(&self) -> String {
        "RECOVERY".to_owned()
    }

    fn digest(&self, secret: &str) -> String {
        format!("digest:{secret}")
    }
}

#[derive(Default)]
struct RecordingMailer {
    sent: std::sync::Mutex<Vec<(String, String)>>,
}

impl RecordingMailer {
    fn last(&self) -> (String, String) {
        self.sent
            .lock()
            .expect("mail log")
            .last()
            .cloned()
            .expect("a sent message")
    }
}

#[async_trait]
impl Mailer for RecordingMailer {
    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.sent
            .lock()
            .expect("mail log")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    async fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.sent
            .lock()
            .expect("mail log")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    async fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
        self.sent
            .lock()
            .expect("mail log")
            .push((to.to_owned(), code.to_owned()));
        Ok(())
    }
}

struct Fixture {
    service: AuthService,
    users: Arc<InMemoryUserRepository>,
    sessions: Arc<InMemorySessionRepository>,
    clock: Arc<FixedClock>,
    mail: Arc<RecordingMailer>,
    directory: Arc<InMemoryDirectoryAuthenticator>,
    settings: Arc<InMemoryAuthSettingsRepository>,
    activity: Arc<domain_operations::fakes::InMemoryActivityRepository>,
}

fn fixture() -> Fixture {
    let users = Arc::new(InMemoryUserRepository::default());
    let tokens = Arc::new(InMemoryTokenRepository::default());
    let sessions = Arc::new(InMemorySessionRepository::default());
    let clock = Arc::new(FixedClock::new(
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    ));
    let mail = Arc::new(RecordingMailer::default());
    let email_changes: Arc<dyn EmailChangeLog> = Arc::new(InMemoryEmailChangeLog::default());
    let directory = Arc::new(InMemoryDirectoryAuthenticator::default());
    let settings = Arc::new(InMemoryAuthSettingsRepository::default());
    let activity = Arc::new(domain_operations::fakes::InMemoryActivityRepository::default());

    let service = AuthService::new(AuthPorts {
        users: users.clone(),
        tokens,
        sessions: sessions.clone(),
        email_changes,
        hasher: Arc::new(PlainHasher),
        totp: Arc::new(CountingTotp),
        secrets: Arc::new(CountingSecrets),
        mailer: mail.clone(),
        captcha: Arc::new(app_auth::NoCaptcha),
        directory: directory.clone(),
        settings: settings.clone(),
        cipher: Arc::new(ReverseCipher),
        clock: clock.clone(),
        activity: Arc::new(app_operations::ActivityService::new(
            activity.clone(),
            clock.clone(),
        )),
    });

    Fixture {
        service,
        users,
        sessions,
        clock,
        mail,
        directory,
        settings,
        activity,
    }
}

fn device_session(user_id: leaf_kernel::id::UserId, name: &str) -> domain_sessions::DeviceSession {
    let at = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    domain_sessions::DeviceSession::new(
        leaf_kernel::id::SessionId::new(),
        user_id,
        name,
        at,
        "2026-12-16T10:00:00Z".parse().expect("valid instant"),
        false,
    )
    .with_client(Some("127.0.0.1".to_owned()), Some("test".to_owned()))
}

fn credentials(identifier: &str, password: &str) -> LoginInput {
    LoginInput {
        identifier: identifier.to_owned(),
        password: password.to_owned(),
        captcha_response: None,
        client_ip: None,
    }
}

fn current_code() -> String {
    CountingTotp
        .code_at("SECRET", 1_797_328_800)
        .expect("a code")
}

/// A captcha that accepts only the response `good`.
struct GoodCaptcha;

impl CaptchaVerifier for GoodCaptcha {
    fn is_enabled(&self) -> bool {
        true
    }

    fn verify(&self, response: Option<&str>) -> bool {
        response == Some("good")
    }
}

fn fixture_with_captcha() -> Fixture {
    let mut fixture = fixture();
    let users = fixture.users.clone();
    let tokens = Arc::new(InMemoryTokenRepository::default());
    let sessions = fixture.sessions.clone();
    let clock = fixture.clock.clone();
    let mail = fixture.mail.clone();
    let email_changes: Arc<dyn EmailChangeLog> = Arc::new(InMemoryEmailChangeLog::default());
    let directory = fixture.directory.clone();
    let settings = fixture.settings.clone();
    let activity = fixture.activity.clone();
    fixture.service = AuthService::new(AuthPorts {
        users,
        tokens,
        sessions,
        email_changes,
        hasher: Arc::new(PlainHasher),
        totp: Arc::new(CountingTotp),
        secrets: Arc::new(CountingSecrets),
        mailer: mail,
        captcha: Arc::new(GoodCaptcha),
        directory,
        settings,
        cipher: Arc::new(ReverseCipher),
        activity: Arc::new(app_operations::ActivityService::new(
            activity,
            clock.clone(),
        )),
        clock,
    });
    fixture
}

#[tokio::test]
async fn registration_creates_an_account_whose_password_verifies() {
    let fixture = fixture();

    let user = fixture
        .service
        .register("user@example.com", "correct horse")
        .await
        .expect("registers");

    assert_eq!(user.email().as_str(), "user@example.com");
    assert_eq!(user.username().expect("derived").as_str(), "user");
    assert!(PlainHasher.verify("correct horse", user.password_hash()));
}

#[tokio::test]
async fn the_first_account_is_the_administrator() {
    let fixture = fixture();

    let first = fixture
        .service
        .register("first@example.com", "pw")
        .await
        .expect("registers");
    let second = fixture
        .service
        .register("second@example.com", "pw")
        .await
        .expect("registers");

    assert!(first.is_admin());
    assert!(!second.is_admin());
}

#[tokio::test]
async fn a_taken_email_is_a_conflict() {
    let fixture = fixture();
    fixture
        .service
        .register("taken@example.com", "pw")
        .await
        .expect("registers");

    let error = fixture
        .service
        .register("taken@example.com", "pw")
        .await
        .expect_err("taken");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_malformed_email_is_rejected() {
    let fixture = fixture();

    let error = fixture
        .service
        .register("not-an-email", "pw")
        .await
        .expect_err("malformed");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn a_mixed_case_username_is_stored_lowercase() {
    let fixture = fixture();

    let user = fixture
        .service
        .register_account(RegisterInput {
            email: "alice@example.com".to_owned(),
            username: Some("Alice".to_owned()),
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect("registers");

    assert_eq!(user.username().expect("username").as_str(), "alice");
}

#[tokio::test]
async fn a_duplicate_username_is_rejected() {
    let fixture = fixture();
    fixture
        .service
        .register_account(RegisterInput {
            email: "first@example.com".to_owned(),
            username: Some("alice".to_owned()),
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect("registers");

    let error = fixture
        .service
        .register_account(RegisterInput {
            email: "second@example.com".to_owned(),
            username: Some("alice".to_owned()),
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect_err("taken");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_user_logs_in_with_username_or_email() {
    let fixture = fixture();
    fixture
        .service
        .register_account(RegisterInput {
            email: "alice@example.com".to_owned(),
            username: Some("alice".to_owned()),
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect("registers");

    assert!(matches!(
        fixture
            .service
            .login(&credentials("alice", "pw"))
            .await
            .expect("login"),
        LoginOutcome::Authenticated(_)
    ));
    assert!(matches!(
        fixture
            .service
            .login(&credentials("alice@example.com", "pw"))
            .await
            .expect("login"),
        LoginOutcome::Authenticated(_)
    ));
}

#[tokio::test]
async fn a_wrong_password_and_an_unknown_email_fail_identically() {
    let fixture = fixture();
    fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let wrong = fixture
        .service
        .login(&credentials("user@example.com", "nope"))
        .await
        .expect_err("wrong password");
    let unknown = fixture
        .service
        .login(&credentials("nobody@example.com", "pw"))
        .await
        .expect_err("unknown");

    assert_eq!(wrong, DomainError::Forbidden);
    assert_eq!(unknown, DomainError::Forbidden);
}

#[tokio::test]
async fn activating_two_factor_issues_recovery_codes_and_challenges_logins() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let activation = fixture
        .service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    let codes = fixture
        .service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");

    assert_ne!(activation.secret, "");
    assert_eq!(codes.len(), app_auth::RECOVERY_CODE_COUNT);

    let outcome = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login");

    let LoginOutcome::Challenge(challenge) = outcome else {
        panic!("a 2FA account must receive a challenge");
    };
    let token = challenge.token;
    let methods = challenge.methods;
    assert!(methods.contains(&ChallengeMethod::Totp));
    assert!(methods.contains(&ChallengeMethod::Recovery));

    let verified = fixture
        .service
        .verify_challenge(&ChallengeVerification {
            token: token.clone(),
            code: current_code(),
        })
        .await
        .expect("challenge verifies");
    assert_eq!(verified.id(), user.id());
}

#[tokio::test]
async fn a_recovery_code_logs_in_once() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    let codes = fixture
        .service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");
    let code = codes.first().cloned().expect("a code");

    let LoginOutcome::Challenge(challenge) = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login")
    else {
        panic!("challenge expected");
    };
    let token = challenge.token;
    fixture
        .service
        .verify_challenge(&ChallengeVerification {
            token,
            code: code.clone(),
        })
        .await
        .expect("recovery code verifies");

    let LoginOutcome::Challenge(challenge) = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login")
    else {
        panic!("challenge expected");
    };
    let token = challenge.token;
    let reused = fixture
        .service
        .verify_challenge(&ChallengeVerification { token, code })
        .await
        .expect_err("a used code is refused");
    assert_eq!(reused, DomainError::Forbidden);
}

#[tokio::test]
async fn regenerating_recovery_codes_replaces_the_old_set() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    fixture
        .service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");

    let regenerated = fixture
        .service
        .regenerate_recovery_codes(user.id(), &current_code())
        .await
        .expect("regenerates");

    assert_eq!(regenerated.len(), app_auth::RECOVERY_CODE_COUNT);
}

#[tokio::test]
async fn confirming_with_a_wrong_code_leaves_the_activation_pending() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");

    let error = fixture
        .service
        .confirm_totp_activation(user.id(), "wrong")
        .await
        .expect_err("wrong code");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn deactivation_needs_a_valid_code_and_turns_two_factor_off() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    fixture
        .service
        .confirm_totp_activation(user.id(), &current_code())
        .await
        .expect("confirms");

    fixture
        .service
        .deactivate_totp(user.id(), &current_code())
        .await
        .expect("deactivates");

    assert!(matches!(
        fixture
            .service
            .login(&credentials("user@example.com", "pw"))
            .await
            .expect("login"),
        LoginOutcome::Authenticated(_)
    ));
}

#[tokio::test]
async fn deactivating_inactive_two_factor_is_a_conflict() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let error = fixture
        .service
        .deactivate_totp(user.id(), "any")
        .await
        .expect_err("not active");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_password_change_requires_the_current_password_and_revokes_sessions() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let device = fixture
        .sessions
        .list_by_user(user.id())
        .await
        .expect("lists");

    assert_eq!(device, Vec::new());
    fixture
        .service
        .change_password(user.id(), "wrong", "new")
        .await
        .expect_err("wrong current");
    let first = device_session(user.id(), "Laptop");
    let second = device_session(user.id(), "Phone");
    fixture.sessions.create(&first).await.expect("creates");
    fixture.sessions.create(&second).await.expect("creates");

    fixture
        .service
        .change_password_keeping_session(user.id(), "pw", "new", Some(first.id()))
        .await
        .expect("changes");

    assert!(matches!(
        fixture
            .service
            .login(&credentials("user@example.com", "pw"))
            .await
            .expect_err("old password refused"),
        DomainError::Forbidden
    ));
    assert!(matches!(
        fixture
            .service
            .login(&credentials("user@example.com", "new"))
            .await
            .expect("new password logs in"),
        LoginOutcome::Authenticated(_)
    ));
    let left = fixture
        .sessions
        .list_by_user(user.id())
        .await
        .expect("lists");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id(), first.id());
    assert_ne!(left[0].id(), second.id());
}

#[tokio::test]
async fn an_unknown_account_is_not_found() {
    let fixture = fixture();

    let error = fixture
        .service
        .find_user(leaf_kernel::id::UserId::new())
        .await
        .expect_err("unknown");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[tokio::test]
async fn the_repository_keeps_what_the_service_wrote() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let found = fixture.users.find_by_id(user.id()).await.expect("lookup");
    assert!(found.is_some());
}

#[tokio::test]
async fn a_password_reset_is_single_use_and_signs_out_sessions() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .request_password_reset("user@example.com")
        .await
        .expect("requests");
    let (_, token) = fixture.mail.last();

    fixture
        .service
        .reset_password(&token, "new")
        .await
        .expect("resets");
    assert!(matches!(
        fixture
            .service
            .reset_password(&token, "again")
            .await
            .expect_err("single use"),
        DomainError::Conflict(_)
    ));
    assert_eq!(
        fixture
            .sessions
            .list_by_user(user.id())
            .await
            .expect("lists"),
        Vec::new()
    );
}

#[tokio::test]
async fn an_unknown_email_reset_request_succeeds_silently() {
    let fixture = fixture();

    fixture
        .service
        .request_password_reset("nobody@example.com")
        .await
        .expect("uniform response");
}

#[tokio::test]
async fn an_expired_reset_token_is_refused() {
    let fixture = fixture();
    fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .request_password_reset("user@example.com")
        .await
        .expect("requests");
    let (_, token) = fixture.mail.last();

    fixture.clock.advance(app_auth::TOKEN_TTL_MINUTES * 60 + 1);

    assert!(matches!(
        fixture
            .service
            .reset_password(&token, "new")
            .await
            .expect_err("expired"),
        DomainError::Conflict(_)
    ));
}

#[tokio::test]
async fn email_change_is_throttled_and_requires_the_password() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    fixture
        .service
        .change_email(user.id(), "wrong", "new1@example.com")
        .await
        .expect_err("wrong password");
    fixture
        .service
        .change_email(user.id(), "pw", "new1@example.com")
        .await
        .expect("changes");
    assert_eq!(
        fixture
            .service
            .find_user(user.id())
            .await
            .expect("loads")
            .email()
            .as_str(),
        "new1@example.com"
    );
    // Same address: no change, no record.
    fixture
        .service
        .change_email(user.id(), "pw", "new1@example.com")
        .await
        .expect("same email ignored");

    fixture
        .service
        .change_email(user.id(), "pw", "new2@example.com")
        .await
        .expect("second change");
    fixture
        .service
        .change_email(user.id(), "pw", "new3@example.com")
        .await
        .expect("third change");
    assert!(matches!(
        fixture
            .service
            .change_email(user.id(), "pw", "new4@example.com")
            .await
            .expect_err("fourth change"),
        DomainError::TooManyRequests(_)
    ));
}

#[tokio::test]
async fn email_verification_marks_the_address_verified_and_change_clears_it() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .request_email_verification(user.id())
        .await
        .expect("requests");
    let (_, token) = fixture.mail.last();

    fixture
        .service
        .verify_email(&token)
        .await
        .expect("verifies");
    assert!(
        fixture
            .service
            .find_user(user.id())
            .await
            .expect("loads")
            .email_verified()
    );

    fixture
        .service
        .change_email(user.id(), "pw", "other@example.com")
        .await
        .expect("changes");
    assert!(
        !fixture
            .service
            .find_user(user.id())
            .await
            .expect("loads")
            .email_verified()
    );
}

#[tokio::test]
async fn externally_managed_accounts_refuse_credential_changes() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .set_external_identity(
            leaf_kernel::id::UserId::new(),
            user.id(),
            Some("ext-1".to_owned()),
            true,
        )
        .await
        .expect("sets");

    assert!(matches!(
        fixture
            .service
            .change_email(user.id(), "pw", "other@example.com")
            .await
            .expect_err("locked"),
        DomainError::Forbidden
    ));
    assert!(matches!(
        fixture
            .service
            .change_username(user.id(), "pw", "other")
            .await
            .expect_err("locked"),
        DomainError::Forbidden
    ));
}

#[tokio::test]
async fn an_external_identifier_is_unique_and_lookup_works() {
    let fixture = fixture();
    let first = fixture
        .service
        .register("first@example.com", "pw")
        .await
        .expect("registers");
    let second = fixture
        .service
        .register("second@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .set_external_identity(
            leaf_kernel::id::UserId::new(),
            first.id(),
            Some("ext-1".to_owned()),
            false,
        )
        .await
        .expect("sets");

    assert_eq_external(
        fixture
            .service
            .find_by_external_id("ext-1")
            .await
            .expect("lookup")
            .map(|user| user.id()),
        Some(first.id()),
    );
    assert!(
        fixture
            .service
            .find_by_external_id("missing")
            .await
            .expect("lookup")
            .is_none()
    );
    assert!(matches!(
        fixture
            .service
            .set_external_identity(
                leaf_kernel::id::UserId::new(),
                second.id(),
                Some("ext-1".to_owned()),
                false,
            )
            .await
            .expect_err("duplicate"),
        DomainError::Conflict(_)
    ));
}

#[tokio::test]
async fn an_enabled_captcha_refuses_a_missing_or_wrong_response_and_accepts_a_valid_one() {
    let fixture = fixture_with_captcha();

    let missing = fixture
        .service
        .login(&LoginInput {
            identifier: "user@example.com".to_owned(),
            password: "pw".to_owned(),
            captcha_response: None,
            client_ip: None,
        })
        .await
        .expect_err("missing captcha");
    assert!(
        matches!(missing, DomainError::Validation { .. }),
        "{missing}"
    );

    let registration = fixture
        .service
        .register_account(RegisterInput {
            email: "new@example.com".to_owned(),
            username: None,
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect_err("registration without captcha");
    assert!(matches!(registration, DomainError::Validation { .. }));

    fixture
        .service
        .register_account(RegisterInput {
            email: "user@example.com".to_owned(),
            username: None,
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: Some("good".to_owned()),
        })
        .await
        .expect("registers with a valid captcha");

    let wrong = fixture
        .service
        .login(&LoginInput {
            identifier: "user@example.com".to_owned(),
            password: "pw".to_owned(),
            captcha_response: Some("bad".to_owned()),
            client_ip: None,
        })
        .await
        .expect_err("wrong captcha");
    assert!(matches!(wrong, DomainError::Validation { .. }));

    let valid = fixture
        .service
        .login(&LoginInput {
            identifier: "user@example.com".to_owned(),
            password: "pw".to_owned(),
            captcha_response: Some("good".to_owned()),
            client_ip: None,
        })
        .await
        .expect("valid captcha");
    assert!(matches!(valid, LoginOutcome::Authenticated(_)));
}

#[tokio::test]
async fn email_mfa_sends_a_code_that_completes_the_challenge_once() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .enable_email_mfa(user.id())
        .await
        .expect("enables email mfa");

    let outcome = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login");
    let LoginOutcome::Challenge(challenge) = outcome else {
        panic!("a challenge is expected");
    };
    assert!(challenge.methods.contains(&ChallengeMethod::Email));
    let code = fixture
        .mail
        .sent
        .lock()
        .expect("mail log")
        .last()
        .expect("a sent code")
        .1
        .clone();

    let verified = fixture
        .service
        .verify_challenge(&ChallengeVerification {
            token: challenge.token.clone(),
            code: code.clone(),
        })
        .await
        .expect("the emailed code verifies");
    assert_eq!(verified.id(), user.id());

    // The emailed code is single use.
    let outcome = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login");
    let LoginOutcome::Challenge(challenge) = outcome else {
        panic!("a challenge is expected");
    };
    let reused = fixture
        .service
        .verify_challenge(&ChallengeVerification {
            token: challenge.token,
            code,
        })
        .await
        .expect_err("a used email code is refused");
    assert_eq!(reused, DomainError::Forbidden);
}

#[tokio::test]
async fn an_expired_email_code_is_refused() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .enable_email_mfa(user.id())
        .await
        .expect("enables email mfa");
    let outcome = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("login");
    let LoginOutcome::Challenge(challenge) = outcome else {
        panic!("a challenge is expected");
    };
    let code = fixture
        .mail
        .sent
        .lock()
        .expect("mail log")
        .last()
        .expect("a sent code")
        .1
        .clone();

    fixture.clock.advance(app_auth::TOKEN_TTL_MINUTES * 60 + 1);
    let expired = fixture
        .service
        .verify_challenge(&ChallengeVerification {
            token: challenge.token,
            code,
        })
        .await
        .expect_err("an expired code is refused");
    assert_eq!(expired, DomainError::Forbidden);
}

#[test]
fn the_two_factor_requirement_covers_administrators_and_all_users() {
    use leaf_kernel::policy::TwoFactorRequirement;

    assert!(!TwoFactorRequirement::None.covers(true));
    assert!(TwoFactorRequirement::Admins.covers(true));
    assert!(!TwoFactorRequirement::Admins.covers(false));
    assert!(TwoFactorRequirement::All.covers(false));
    assert!(TwoFactorRequirement::All.covers(true));
}

#[tokio::test]
async fn a_user_covered_by_the_two_factor_requirement_is_flagged_until_enrolled() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    let requirement = leaf_kernel::policy::TwoFactorRequirement::Admins;

    assert!(AuthService::two_factor_required(&user, true, requirement));
    assert!(!AuthService::two_factor_required(&user, false, requirement));

    fixture
        .service
        .enable_email_mfa(user.id())
        .await
        .expect("enables email mfa");
    let enrolled = fixture.service.find_user(user.id()).await.expect("reads");
    assert!(!AuthService::two_factor_required(
        &enrolled,
        true,
        requirement
    ));
}

#[tokio::test]
async fn an_admin_password_reset_changes_the_password_and_revokes_sessions() {
    let fixture = fixture();
    let user = fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let device = device_session(user.id(), "Laptop");
    fixture.sessions.create(&device).await.expect("creates");

    fixture
        .service
        .set_password_as_admin(leaf_kernel::id::UserId::new(), user.id(), "new password")
        .await
        .expect("resets");

    assert!(matches!(
        fixture
            .service
            .login(&credentials("user@example.com", "pw"))
            .await
            .expect_err("old password refused"),
        DomainError::Forbidden
    ));
    assert!(matches!(
        fixture
            .service
            .login(&credentials("user@example.com", "new password"))
            .await
            .expect("new password logs in"),
        LoginOutcome::Authenticated(_)
    ));
    assert_eq!(
        fixture
            .sessions
            .list_by_user(user.id())
            .await
            .expect("lists"),
        Vec::new()
    );
}

#[tokio::test]
async fn an_admin_password_reset_for_an_unknown_account_is_not_found() {
    let fixture = fixture();

    let error = fixture
        .service
        .set_password_as_admin(
            leaf_kernel::id::UserId::new(),
            leaf_kernel::id::UserId::new(),
            "new password",
        )
        .await
        .expect_err("unknown account");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[tokio::test]
async fn ldap_login_uses_the_directory_when_enabled_and_refuses_wrong_credentials() {
    let fixture = fixture();
    fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let incomplete = fixture
        .service
        .save_ldap(
            true,
            String::new(),
            389,
            "cn=admin,dc=example,dc=com".to_owned(),
            Some("directory-secret".to_owned()),
            "ou=people,dc=example,dc=com".to_owned(),
            false,
        )
        .await
        .expect_err("a server is required");
    assert!(
        matches!(
            incomplete,
            DomainError::Validation {
                field: "server",
                ..
            }
        ),
        "{incomplete}"
    );

    let saved = fixture
        .service
        .save_ldap(
            true,
            "ldap.example.com".to_owned(),
            636,
            "cn=admin,dc=example,dc=com".to_owned(),
            Some("directory-secret".to_owned()),
            "ou=people,dc=example,dc=com".to_owned(),
            true,
        )
        .await
        .expect("saves LDAP");
    assert!(saved.is_enabled());
    assert_eq!(saved.bind_password_ciphertext(), Some("terces-yrotcerid"));
    assert_eq!(
        fixture.service.ldap().await.expect("loads"),
        Some(saved.clone())
    );

    fixture
        .directory
        .accept_password(Some("directory-pw".to_owned()));
    let accepted = fixture
        .service
        .login(&credentials("user@example.com", "directory-pw"))
        .await
        .expect("directory credentials log in");
    assert!(matches!(accepted, LoginOutcome::Authenticated(_)));

    let refused = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect_err("the local password does not bypass LDAP");
    assert_eq!(refused, DomainError::Forbidden);

    // Updating the server without a new password keeps the stored ciphertext.
    let updated = fixture
        .service
        .save_ldap(
            true,
            "ldap2.example.com".to_owned(),
            636,
            "cn=admin,dc=example,dc=com".to_owned(),
            None,
            "ou=people,dc=example,dc=com".to_owned(),
            true,
        )
        .await
        .expect("updates LDAP");
    assert_eq!(
        updated.bind_password_ciphertext(),
        saved.bind_password_ciphertext()
    );
}

#[tokio::test]
async fn throttle_bans_after_repeated_failures_and_recovers_after_the_wait() {
    let fixture = fixture();
    fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");

    let saved = fixture
        .service
        .save_throttle(2, 60)
        .await
        .expect("saves throttle");
    assert_eq!(saved.max_attempts(), 2);
    assert_eq!(saved.ban_seconds(), 60);
    assert_eq!(fixture.service.throttle().await.expect("loads"), saved);

    for _ in 0..2 {
        let failed = fixture
            .service
            .login(&credentials("user@example.com", "wrong"))
            .await
            .expect_err("wrong password");
        assert_eq!(failed, DomainError::Forbidden);
    }

    let banned = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect_err("banned");
    assert_eq!(
        banned,
        DomainError::RateLimited {
            retry_after_seconds: 60
        }
    );

    fixture.clock.advance(61);
    let recovered = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("ban elapsed");
    assert!(matches!(recovered, LoginOutcome::Authenticated(_)));
}

#[tokio::test]
async fn a_successful_login_clears_previous_failures() {
    let fixture = fixture();
    fixture
        .service
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .save_throttle(2, 60)
        .await
        .expect("saves throttle");

    fixture
        .service
        .login(&credentials("user@example.com", "wrong"))
        .await
        .expect_err("wrong password");
    fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("succeeds");
    fixture
        .service
        .login(&credentials("user@example.com", "wrong"))
        .await
        .expect_err("wrong password");
    let accepted = fixture
        .service
        .login(&credentials("user@example.com", "pw"))
        .await
        .expect("not banned");
    assert!(matches!(accepted, LoginOutcome::Authenticated(_)));
}

fn assert_eq_external(
    actual: Option<leaf_kernel::id::UserId>,
    expected: Option<leaf_kernel::id::UserId>,
) {
    assert_eq!(actual, expected);
}

fn fixture_with_notifications(
    mail_enabled: bool,
    fail_delivery: bool,
) -> (
    Fixture,
    Arc<InMemoryNotificationSettings>,
    Arc<leaf_kernel::fakes::RecordingMailer>,
) {
    use app_notifications::NotificationService;
    use domain_notifications::fakes::InMemoryNotificationPreferenceRepository;

    let users = Arc::new(InMemoryUserRepository::default());
    let tokens = Arc::new(InMemoryTokenRepository::default());
    let sessions = Arc::new(InMemorySessionRepository::default());
    let clock = Arc::new(FixedClock::new(
        "2026-12-15T10:00:00Z".parse().expect("valid instant"),
    ));
    let mail = Arc::new(RecordingMailer::default());
    let email_changes: Arc<dyn EmailChangeLog> = Arc::new(InMemoryEmailChangeLog::default());
    let directory = Arc::new(InMemoryDirectoryAuthenticator::default());
    let settings = Arc::new(InMemoryAuthSettingsRepository::default());
    let notification_settings = Arc::new(InMemoryNotificationSettings::default());
    notification_settings.set_mail_enabled(mail_enabled);
    let notification_mailer = Arc::new(leaf_kernel::fakes::RecordingMailer::default());
    if fail_delivery {
        notification_mailer.fail_with(Some("the mail server rejected the message".to_owned()));
    }
    let notifications = Arc::new(NotificationService::new(
        users.clone(),
        Arc::new(InMemoryNotificationPreferenceRepository::default()),
        notification_settings.clone(),
        notification_mailer.clone(),
        Arc::new(InMemoryEmailTemplateRepository::default()),
    ));
    let activity = Arc::new(domain_operations::fakes::InMemoryActivityRepository::default());
    let service = AuthService::new(AuthPorts {
        users: users.clone(),
        tokens,
        sessions: sessions.clone(),
        email_changes,
        hasher: Arc::new(PlainHasher),
        totp: Arc::new(CountingTotp),
        secrets: Arc::new(CountingSecrets),
        mailer: mail.clone(),
        captcha: Arc::new(app_auth::NoCaptcha),
        directory: directory.clone(),
        settings: settings.clone(),
        cipher: Arc::new(ReverseCipher),
        clock: clock.clone(),
        activity: Arc::new(app_operations::ActivityService::new(
            activity.clone(),
            clock.clone(),
        )),
    })
    .with_notifier(notifications);
    (
        Fixture {
            service,
            users,
            sessions,
            clock,
            mail,
            directory,
            settings,
            activity,
        },
        notification_settings,
        notification_mailer,
    )
}

#[tokio::test]
async fn account_creation_and_password_change_emit_notifications() {
    let (fixture, _, notification_mailer) = fixture_with_notifications(true, false);

    let user = fixture
        .service
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let messages = notification_mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "owner@example.com");
    assert_eq!(messages[0].subject, "Your account was created");

    let mut stored = fixture
        .users
        .find_by_id(user.id())
        .await
        .expect("lookup")
        .expect("present");
    stored.verify_email();
    fixture.users.update(&stored).await.expect("updated");
    fixture
        .service
        .change_password(user.id(), "pw", "new password")
        .await
        .expect("password changes");
    let messages = notification_mailer.messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].subject, "Your password was changed");
}

#[tokio::test]
async fn mail_disabled_skips_email_and_registration_still_succeeds() {
    let (fixture, _, notification_mailer) = fixture_with_notifications(false, false);

    let user = fixture
        .service
        .register("owner@example.com", "pw")
        .await
        .expect("registration succeeds without mail");
    assert_eq!(user.email().as_str(), "owner@example.com");
    assert_eq!(notification_mailer.messages(), Vec::new());
}

#[tokio::test]
async fn disabled_account_created_toggle_skips_email() {
    let (fixture, notification_settings, notification_mailer) =
        fixture_with_notifications(true, false);
    notification_settings.set_event_enabled(NotificationKind::AccountCreated, false);

    fixture
        .service
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    assert_eq!(notification_mailer.messages(), Vec::new());
}

#[tokio::test]
async fn notification_delivery_failure_does_not_fail_the_action() {
    let (fixture, _, notification_mailer) = fixture_with_notifications(true, true);

    let user = fixture
        .service
        .register("owner@example.com", "pw")
        .await
        .expect("registration succeeds when the mail server rejects the message");
    let mut stored = fixture
        .users
        .find_by_id(user.id())
        .await
        .expect("lookup")
        .expect("present");
    stored.verify_email();
    fixture.users.update(&stored).await.expect("updated");
    fixture
        .service
        .set_password_as_admin(leaf_kernel::id::UserId::new(), user.id(), "reset by admin")
        .await
        .expect("password change succeeds when delivery fails");
    assert_eq!(notification_mailer.messages(), Vec::new());
}

#[tokio::test]
async fn account_changes_record_activity_with_actor_and_subject() {
    use domain_operations::{ActivityFilter, ActivityRepository as _};

    let fixture = fixture();
    let user = fixture
        .service
        .register("activity@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .service
        .change_username(user.id(), "pw", "renamed")
        .await
        .expect("renames");
    fixture
        .service
        .change_email(user.id(), "pw", "new@example.com")
        .await
        .expect("changes email");

    let records = fixture
        .activity
        .list(&ActivityFilter::default())
        .await
        .expect("listed");
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].event(), "user:create");
    assert_eq!(records[0].actor(), Some(user.id()));
    assert_eq!(
        records[0].subjects(),
        &[domain_operations::ActivitySubject::user(user.id())]
    );
    assert_eq!(records[1].event(), "user:username.update");
    assert_eq!(records[1].actor(), Some(user.id()));
    assert_eq!(records[1].properties()["new"], "renamed");
    assert_eq!(records[2].event(), "user:email.update");
    assert_eq!(records[2].properties()["old"], "activity@example.com");
    assert_eq!(records[2].properties()["new"], "new@example.com");
}
