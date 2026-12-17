//! `AuthService` and the ports it needs: password hashing and TOTP.

pub mod password;
pub mod security;
pub mod service;

pub use password::{PasswordHasher, TotpProvider};
pub use security::{DeviceInfo, LoginAttempt, LoginOutcome, SecurityService};
pub use service::{AuthService, Authenticated, Credentials, TotpActivation};
