//! Users: accounts that log into the panel, own servers and administer it.

pub mod directory;
pub mod email;
pub mod password;
pub mod profile;
pub mod repository;
pub mod token;
pub mod token_repository;
pub mod user;
pub mod username;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use directory::{AuthSettingsRepository, DirectoryAuthenticator, LdapSettings, LoginThrottle};
pub use email::Email;
pub use password::PasswordHash;
pub use profile::{AppearanceMode, AvatarProvider, ProfilePreferences};
pub use repository::UserRepository;
pub use token::{AuthToken, TokenKind};
pub use token_repository::TokenRepository;
pub use user::User;
pub use username::Username;
