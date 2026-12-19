//! A database provisioned for one server on a database host.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::ids::{DatabaseHostId, ServerDatabaseId};
use crate::naming::{validate_remote, validate_stored_identifier};

/// A server's database, user, grant, and encrypted password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerDatabase {
    id: ServerDatabaseId,
    server_id: ServerId,
    host_id: DatabaseHostId,
    name: String,
    username: String,
    password_ciphertext: String,
    remote: String,
    max_connections: Option<u32>,
}

impl ServerDatabase {
    /// Build a provisioned database record.
    ///
    /// The name and username carry the server prefix and are validated against
    /// the stored identifier pattern. The password is stored encrypted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an identifier, the ciphertext,
    /// or the remote access pattern is malformed.
    #[expect(
        clippy::too_many_arguments,
        reason = "a database record carries its host, identifiers, credentials, and limit"
    )]
    pub fn new(
        id: ServerDatabaseId,
        server_id: ServerId,
        host_id: DatabaseHostId,
        name: String,
        username: String,
        password_ciphertext: String,
        remote: String,
        max_connections: Option<u32>,
    ) -> Result<Self, DomainError> {
        validate_stored_identifier("name", &name)?;
        validate_stored_identifier("username", &username)?;
        validate_remote(&remote)?;
        if password_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }

        Ok(Self {
            id,
            server_id,
            host_id,
            name,
            username,
            password_ciphertext,
            remote,
            max_connections,
        })
    }

    /// The database identifier.
    #[must_use]
    pub fn id(&self) -> ServerDatabaseId {
        self.id
    }

    /// The owning server.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The host it lives on.
    #[must_use]
    pub fn host_id(&self) -> DatabaseHostId {
        self.host_id
    }

    /// The prefixed database name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The prefixed user name.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The encrypted password, for the adapter that decrypts it.
    #[must_use]
    pub fn password_ciphertext(&self) -> &str {
        &self.password_ciphertext
    }

    /// The remote access pattern the user is created for.
    #[must_use]
    pub fn remote(&self) -> &str {
        &self.remote
    }

    /// The connection limit, when set.
    #[must_use]
    pub fn max_connections(&self) -> Option<u32> {
        self.max_connections
    }

    /// Replace the encrypted password after a successful rotation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn set_password_ciphertext(&mut self, ciphertext: String) -> Result<(), DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }
        self.password_ciphertext = ciphertext;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_database_validates_its_prefixed_identifiers_and_remote() {
        let database = ServerDatabase::new(
            ServerDatabaseId::new(),
            ServerId::new(),
            DatabaseHostId::new(),
            "abc12345_app".to_owned(),
            "abc12345_app".to_owned(),
            "ciphertext".to_owned(),
            "%".to_owned(),
            Some(50),
        )
        .expect("a valid database");
        assert_eq!(database.max_connections(), Some(50));

        let invalid = ServerDatabase::new(
            ServerDatabaseId::new(),
            ServerId::new(),
            DatabaseHostId::new(),
            "abc12345_app;drop".to_owned(),
            "abc12345_app".to_owned(),
            "ciphertext".to_owned(),
            "%".to_owned(),
            None,
        );
        assert!(invalid.is_err());
    }
}
