//! The node's capability-authenticated SFTP endpoint.
//!
//! Traffic-heavy SFTP sessions connect directly to the node with a short-lived
//! single-use capability the panel minted. The endpoint verifies the capability
//! with public material only, asks the panel to validate the login and
//! permission over the authenticated node channel, serves the instance's files
//! through [`SftpFilesystem`], and records one audit record per closed session.

mod audit;
mod endpoint;
mod filesystem;
mod login;

#[cfg(test)]
mod tests;

pub use audit::{SftpAuditRecord, SftpSessionCloseReason, SftpSessionId};
pub use endpoint::{SFTP_ACTION, SftpEndpoint, SftpSession};
pub use filesystem::{SftpFilesystem, SftpFilesystems};
pub use login::{SftpLoginAttempt, SftpPanelValidator};
