//! Pg repositories: adapters for the domain repository ports.
//!
//! Every adapter maps explicitly in both directions: `SeaORM` rows become
//! domain entities here and nowhere else, and the domain never sees a
//! `SeaORM` type.

pub mod access;
pub mod active_organization;
mod aggregate;
pub mod api_key;
pub mod audit;
pub mod auth;
pub mod backup_hosts;
pub mod challenge;
pub mod config_revision;
pub mod databases;
pub mod eggs;
pub mod email_log;
pub mod error;
pub mod identity;
pub mod mount;
pub mod node;
pub mod notifications;
pub mod organization;
pub mod parity;
pub mod role;
pub mod schedule;
pub mod security;
pub mod server;
pub mod session;
pub mod session_issuer;
pub mod settings;
pub mod timestamp;
pub mod transfer;
pub mod user;
pub mod webhook;
pub use eggs::{PgEggCatalogCache, PgEggRepository, PgEggUsage, PgEggVariableRepository};

pub use access::PgSubuserRepository;
pub use active_organization::PgActiveOrganizationStore;
pub use api_key::PgApiKeyRepository;
pub use audit::{PgAuditRepository, PgAuditSink, PgAuditUnitOfWork};
pub use auth::PgTokenRepository;
pub use backup_hosts::{
    PgBackupHostRepository, PgBackupSettingsRepository, PgPendingUploadRepository,
    PgRestoreRepository,
};
pub use challenge::PgChallengeStore;
pub use config_revision::PgNodeConfigRevisionRepository;
pub use databases::{PgDatabaseHostRepository, PgServerDatabaseRepository};
pub use email_log::PgEmailChangeLog;
pub use identity::{
    PgEmailChangeRepository, PgIdentityProviderRepository, PgLinkedIdentityRepository,
    PgPasskeyRepository,
};
pub use mount::PgMountRepository;
pub use node::PgNodeRepository;
pub use notifications::PgNotificationPreferenceRepository;
pub use organization::PgOrganizationRepository;
pub use parity::*;
pub use role::PgRoleRepository;
pub use schedule::PgScheduleRepository;
pub use security::{
    PgAuthSettingsRepository, PgContainerRepository, PgFileRepository,
    PgInstalledApplicationRepository, PgSftpCredentialRepository, PgVirtAiOverrideRepository,
    PgVirtAiSettingsRepository, PgVirtAiStore,
};
pub use server::PgServerRepository;
pub use session::PgSessionRepository;
pub use session_issuer::DeviceSessionIssuer;
pub use settings::PgSettingsRepository;
pub use transfer::{PgTransferBatchRepository, PgTransferRepository};
pub use user::PgUserRepository;
pub use webhook::PgWebhookRepository;
