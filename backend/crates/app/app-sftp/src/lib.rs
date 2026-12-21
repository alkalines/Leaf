//! Panel SFTP sessions: authenticate the SFTP login, authorize the server,
//! mint a scoped single-use capability, and return the node's SFTP endpoint.
//!
//! SFTP bytes travel directly between the client and the node's
//! capability-authenticated endpoint; the panel is never in the byte path.

pub mod access;
pub mod account;
pub mod auth;
pub mod endpoint;
pub mod grant;
pub mod service;

pub use access::SftpAccessResolver;
pub use account::{SftpAccount, SftpLoginName};
pub use auth::{SftpAuthenticator, SftpIdentity};
pub use endpoint::SftpEndpoint;
pub use grant::SftpSessionGrant;
pub use service::{SftpLoginCheck, SftpLoginDecision, SftpSessionService};
