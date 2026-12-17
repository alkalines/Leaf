//! Pg repositories: adapters for the domain repository ports.
//!
//! Every adapter maps explicitly in both directions: `SeaORM` rows become
//! domain entities here and nowhere else, and the domain never sees a
//! `SeaORM` type.

pub mod access;
mod aggregate;
pub mod error;
pub mod node;
pub mod parity;
pub mod security;
pub mod server;
pub mod user;

pub use access::{PgRoleRepository, PgSubuserRepository};
pub use node::PgNodeRepository;
pub use parity::*;
pub use security::{
    PgContainerRepository, PgFileRepository, PgInstalledApplicationRepository,
    PgLoginCodeRepository, PgSecuritySettingsRepository, PgSftpCredentialRepository,
    PgUserSessionRepository, PgVirtAiOverrideRepository, PgVirtAiSettingsRepository, PgVirtAiStore,
};
pub use server::PgServerRepository;
pub use user::PgUserRepository;
