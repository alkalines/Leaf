//! Users: accounts that log into the panel, own servers and administer it.

pub mod email;
pub mod password;
pub mod repository;
pub mod user;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use email::Email;
pub use password::PasswordHash;
pub use repository::UserRepository;
pub use user::User;
