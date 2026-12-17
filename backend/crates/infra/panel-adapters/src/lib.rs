//! Infrastructure adapters for the panel operations ports: outgoing mail,
//! LDAP directory authentication, host information, update manifests, SSL
//! certificates, and database maintenance.

pub mod certificates;
pub mod database;
pub mod directory;
pub mod host;
pub mod mail;
pub mod updates;

pub use certificates::{AcmeChallenges, CertificateService};
pub use database::PgDatabaseMaintenance;
pub use directory::LdapDirectoryAuthenticator;
pub use host::SystemPanelHost;
pub use mail::SmtpMailer;
pub use updates::HttpUpdateSource;
