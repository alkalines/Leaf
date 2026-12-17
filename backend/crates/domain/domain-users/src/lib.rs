//! Users: accounts that log into the panel, own servers and administer it.

pub mod code;
pub mod email;
pub mod password;
pub mod repository;
pub mod security;
pub mod session;
pub mod user;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use code::{CodeKind, LoginCode, LoginCodeRepository};
pub use email::Email;
pub use password::PasswordHash;
pub use repository::UserRepository;
pub use security::{
    DirectoryAuthenticator, LdapSettings, LoginThrottle, PanelCertificate, SecuritySettings,
    SecuritySettingsRepository, SocialLoginSettings,
};
pub use session::{SessionKind, UserSession, UserSessionRepository};
pub use user::User;
