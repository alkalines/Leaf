//! Administrator-defined database hosts.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::ids::DatabaseHostId;

/// A MySQL or MariaDB host the panel provisions server databases on.
///
/// The administrator password is stored as the ciphertext the cipher produced
/// and is never exposed by a read model; the service decrypts it only to call
/// the [`crate::ports::DatabaseHost`] port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseHost {
    id: DatabaseHostId,
    name: String,
    hostname: String,
    port: u16,
    admin_username: String,
    password_ciphertext: String,
    max_databases: u32,
    nodes: BTreeSet<NodeId>,
}

impl DatabaseHost {
    /// Register a database host.
    ///
    /// `max_databases` of zero means the host has no database limit.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name, hostname, port,
    /// username, or ciphertext is missing or malformed.
    #[expect(
        clippy::too_many_arguments,
        reason = "a database host carries its connection fields and limits together"
    )]
    pub fn new(
        id: DatabaseHostId,
        name: String,
        hostname: String,
        port: u16,
        admin_username: String,
        password_ciphertext: String,
        max_databases: u32,
        nodes: impl IntoIterator<Item = NodeId>,
    ) -> Result<Self, DomainError> {
        validate_name(&name)?;
        validate_hostname(&hostname)?;
        validate_port(port)?;
        validate_username(&admin_username)?;
        if password_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }

        Ok(Self {
            id,
            name,
            hostname,
            port,
            admin_username,
            password_ciphertext,
            max_databases,
            nodes: nodes.into_iter().collect(),
        })
    }

    /// The host identifier.
    #[must_use]
    pub fn id(&self) -> DatabaseHostId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The host name or address.
    #[must_use]
    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    /// The TCP port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The administrator user name.
    #[must_use]
    pub fn admin_username(&self) -> &str {
        &self.admin_username
    }

    /// The encrypted administrator password, for the adapter that decrypts it.
    #[must_use]
    pub fn password_ciphertext(&self) -> &str {
        &self.password_ciphertext
    }

    /// Whether administrator credentials are stored.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        !self.password_ciphertext.is_empty()
    }

    /// The maximum database count; zero means unlimited.
    #[must_use]
    pub fn max_databases(&self) -> u32 {
        self.max_databases
    }

    /// The nodes associated with this host; empty means the host is global.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// Whether the host has no node associations and is therefore global.
    #[must_use]
    pub fn is_global(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Whether the host is associated with `node`.
    #[must_use]
    pub fn is_linked_to(&self, node: NodeId) -> bool {
        self.nodes.contains(&node)
    }

    /// Whether this host may serve a database for `node`.
    ///
    /// A host linked to the node is eligible. A global host is eligible only
    /// when random host selection is enabled.
    #[must_use]
    pub fn is_eligible_for(&self, node: NodeId, random_selection_enabled: bool) -> bool {
        self.is_linked_to(node) || (random_selection_enabled && self.is_global())
    }

    /// Whether the host is full at `database_count`.
    ///
    /// A maximum of zero means unlimited, so such a host is never full.
    #[must_use]
    pub fn is_full(&self, database_count: u32) -> bool {
        self.max_databases > 0 && database_count >= self.max_databases
    }

    /// Whether a node-restricted administrator may see this host.
    ///
    /// A restricted administrator sees hosts associated with their nodes and
    /// global hosts; an unrestricted administrator sees every host.
    #[must_use]
    pub fn is_visible_to(&self, allowed_nodes: Option<&BTreeSet<NodeId>>) -> bool {
        allowed_nodes.is_none_or(|allowed| {
            self.nodes.is_empty() || self.nodes.iter().any(|node| allowed.contains(node))
        })
    }

    /// Replace the display name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or too long.
    pub fn set_name(&mut self, name: String) -> Result<(), DomainError> {
        validate_name(&name)?;
        self.name = name;
        Ok(())
    }

    /// Replace the host name or address.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the hostname is blank or
    /// contains a disallowed character.
    pub fn set_hostname(&mut self, hostname: String) -> Result<(), DomainError> {
        validate_hostname(&hostname)?;
        self.hostname = hostname;
        Ok(())
    }

    /// Replace the port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero.
    pub fn set_port(&mut self, port: u16) -> Result<(), DomainError> {
        validate_port(port)?;
        self.port = port;
        Ok(())
    }

    /// Replace the administrator user name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the username is blank or
    /// contains a disallowed character.
    pub fn set_admin_username(&mut self, username: String) -> Result<(), DomainError> {
        validate_username(&username)?;
        self.admin_username = username;
        Ok(())
    }

    /// Replace the encrypted administrator password.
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

    /// Replace the maximum database count; zero means unlimited.
    pub fn set_max_databases(&mut self, max_databases: u32) {
        self.max_databases = max_databases;
    }

    /// Replace the associated nodes; an empty set makes the host global.
    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = NodeId>) {
        self.nodes = nodes.into_iter().collect();
    }
}

fn validate_name(name: &str) -> Result<(), DomainError> {
    if name.trim().is_empty() {
        return Err(DomainError::validation("name", "blank"));
    }
    if name.chars().count() > 100 {
        return Err(DomainError::validation(
            "name",
            "must be at most 100 characters",
        ));
    }
    Ok(())
}

fn validate_hostname(hostname: &str) -> Result<(), DomainError> {
    if hostname.is_empty() || hostname.len() > 253 {
        return Err(DomainError::validation("hostname", "blank or too long"));
    }
    let allowed = |character: char| {
        character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | ':')
    };
    if !hostname.chars().all(allowed) {
        return Err(DomainError::validation(
            "hostname",
            "contains characters outside a host name or address",
        ));
    }
    Ok(())
}

fn validate_port(port: u16) -> Result<(), DomainError> {
    if port == 0 {
        return Err(DomainError::validation(
            "port",
            "must be between 1 and 65535",
        ));
    }
    Ok(())
}

fn validate_username(username: &str) -> Result<(), DomainError> {
    if username.is_empty() || username.len() > 64 {
        return Err(DomainError::validation("username", "blank or too long"));
    }
    let allowed =
        |character: char| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.');
    if !username.chars().all(allowed) {
        return Err(DomainError::validation(
            "username",
            "contains characters outside letters, digits, underscore, hyphen, and dot",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(max_databases: u32, nodes: Vec<NodeId>) -> DatabaseHost {
        DatabaseHost::new(
            DatabaseHostId::new(),
            "primary".to_owned(),
            "db.internal".to_owned(),
            3306,
            "root".to_owned(),
            "ciphertext".to_owned(),
            max_databases,
            nodes,
        )
        .expect("a valid host")
    }

    #[test]
    fn a_host_reports_full_when_the_count_reaches_its_limit() {
        let host = host(10, Vec::new());
        assert!(!host.is_full(9));
        assert!(host.is_full(10));
        assert!(host.is_full(11));
    }

    #[test]
    fn a_zero_limit_means_unlimited() {
        let host = host(0, Vec::new());
        assert!(!host.is_full(u32::MAX));
    }

    #[test]
    fn a_host_without_nodes_is_global_and_linked_hosts_need_a_matching_node() {
        let global = host(0, Vec::new());
        assert!(global.is_global());

        let node = NodeId::new();
        let linked = host(0, vec![node]);
        assert!(!linked.is_global());
        assert!(linked.is_linked_to(node));
        assert!(!linked.is_linked_to(NodeId::new()));
    }

    #[test]
    fn a_global_host_is_eligible_only_with_random_selection() {
        let node = NodeId::new();
        let global = host(0, Vec::new());
        assert!(!global.is_eligible_for(node, false));
        assert!(global.is_eligible_for(node, true));

        let linked = host(0, vec![node]);
        assert!(linked.is_eligible_for(node, false));
        assert!(linked.is_eligible_for(node, true));

        let foreign = host(0, vec![NodeId::new()]);
        assert!(!foreign.is_eligible_for(node, false));
        assert!(!foreign.is_eligible_for(node, true));
    }

    #[test]
    fn a_restricted_admin_sees_linked_and_global_hosts_only() {
        let first = NodeId::new();
        let second = NodeId::new();
        let allowed = BTreeSet::from([first]);
        let global = host(0, Vec::new());
        let linked = host(0, vec![first]);
        let foreign = host(0, vec![second]);

        assert!(global.is_visible_to(Some(&allowed)));
        assert!(linked.is_visible_to(Some(&allowed)));
        assert!(!foreign.is_visible_to(Some(&allowed)));
        assert!(foreign.is_visible_to(None));
    }

    #[test]
    fn an_invalid_port_or_hostname_is_rejected() {
        assert!(
            DatabaseHost::new(
                DatabaseHostId::new(),
                "primary".to_owned(),
                "db.internal".to_owned(),
                0,
                "root".to_owned(),
                "ciphertext".to_owned(),
                10,
                Vec::new(),
            )
            .is_err()
        );
        assert!(
            DatabaseHost::new(
                DatabaseHostId::new(),
                "primary".to_owned(),
                "db internal".to_owned(),
                3306,
                "root".to_owned(),
                "ciphertext".to_owned(),
                10,
                Vec::new(),
            )
            .is_err()
        );
    }
}
