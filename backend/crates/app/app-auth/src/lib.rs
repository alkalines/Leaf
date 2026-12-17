//! `AuthService` and the ports it needs: password hashing, TOTP, secrets,
//! mail, captcha, and the email-change log.

pub mod email_log;
pub mod password;
pub mod ports;
pub mod service;
pub mod session;
mod throttle;

pub use email_log::{EmailChangeLog, InMemoryEmailChangeLog};
pub use password::{PasswordHasher, TotpProvider};
pub use ports::{CaptchaVerifier, Mailer, NoCaptcha, SecretGenerator};
pub use service::{
    AuthPorts, AuthService, Challenge, ChallengeMethod, ChallengeVerification, LoginInput,
    LoginOutcome, RECOVERY_CODE_COUNT, RegisterInput, TOKEN_TTL_MINUTES, TotpActivation,
};
pub use session::{SUPPORT_SESSION_NAME, SessionService, SessionStart};
