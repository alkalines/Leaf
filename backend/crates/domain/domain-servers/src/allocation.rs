//! A node port allocation a server can claim.

use std::net::IpAddr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId};
use serde::{Deserialize, Serialize};

/// One ip and port on a node, optionally bound to a server.
///
/// An allocation belongs to exactly one node and at most one server. Binding is
/// the only way to attach it, and it refuses a second server, so two servers can
/// never be handed the same port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allocation {
    id: AllocationId,
    node_id: NodeId,
    ip: IpAddr,
    port: u16,
    server_id: Option<ServerId>,
    alias: Option<String>,
    notes: String,
    primary: bool,
    locked: bool,
    show_port: bool,
}

impl Allocation {
    /// Create a free allocation on a node.
    #[must_use]
    pub fn new(id: AllocationId, node_id: NodeId, ip: IpAddr, port: u16) -> Self {
        Self {
            id,
            node_id,
            ip,
            port,
            server_id: None,
            alias: None,
            notes: String::new(),
            primary: false,
            locked: false,
            show_port: true,
        }
    }

    /// The allocation identifier.
    #[must_use]
    pub fn id(&self) -> AllocationId {
        self.id
    }

    /// The node that owns the port.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The address the port is bound to.
    #[must_use]
    pub fn ip(&self) -> IpAddr {
        self.ip
    }

    /// The port number.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The server holding the allocation, if any.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// Whether the allocation is free.
    #[must_use]
    pub fn is_free(&self) -> bool {
        self.server_id.is_none()
    }

    /// The operator notes attached to the allocation.
    #[must_use]
    pub fn notes(&self) -> &str {
        &self.notes
    }

    /// The optional operator alias.
    #[must_use]
    pub fn alias(&self) -> Option<&str> {
        self.alias.as_deref()
    }

    /// Set or clear the alias.
    pub fn set_alias(&mut self, alias: Option<String>) {
        self.alias = alias;
    }

    /// Whether this is the server's primary allocation.
    #[must_use]
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// Whether an administrator locked the allocation.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Whether the port is shown publicly.
    #[must_use]
    pub fn show_port(&self) -> bool {
        self.show_port
    }

    /// Set the notes.
    pub fn set_notes(&mut self, notes: String) {
        self.notes = notes;
    }

    /// Mark or clear the primary flag.
    pub fn set_primary(&mut self, primary: bool) {
        self.primary = primary;
    }

    /// Lock or unlock the allocation.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Show or hide the port.
    pub fn set_show_port(&mut self, show: bool) {
        self.show_port = show;
    }

    /// The address shown to clients: `ip:port`, or just the IP when the port
    /// display is disabled.
    #[must_use]
    pub fn display_address(&self) -> String {
        if self.show_port {
            format!("{}:{}", self.ip, self.port)
        } else {
            self.ip.to_string()
        }
    }

    /// Restore stored attributes, used by adapters when loading rows.
    pub fn restore_attributes(
        &mut self,
        notes: String,
        primary: bool,
        locked: bool,
        show_port: bool,
    ) {
        self.notes = notes;
        self.primary = primary;
        self.locked = locked;
        self.show_port = show_port;
    }
    /// Bind the allocation to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when another server already holds it.
    pub fn bind(&mut self, server_id: ServerId) -> Result<(), DomainError> {
        match self.server_id {
            Some(current) if current == server_id => Ok(()),
            Some(_) => Err(DomainError::conflict(
                "allocation is already bound to another server",
            )),
            None => {
                self.server_id = Some(server_id);
                Ok(())
            }
        }
    }

    /// Release the allocation so another server can claim it.
    pub fn release(&mut self) {
        self.server_id = None;
        self.alias = None;
        self.notes.clear();
        self.primary = false;
        self.locked = false;
        self.show_port = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allocation() -> Allocation {
        Allocation::new(
            AllocationId::new(),
            NodeId::new(),
            "10.210.0.10".parse().expect("a valid address"),
            25565,
        )
    }

    #[test]
    fn fresh_allocation_is_free_and_carries_ip_and_port() {
        let allocation = allocation();

        assert!(allocation.is_free());
        assert_eq!(allocation.port(), 25565);
        assert_eq!(
            allocation.ip(),
            "10.210.0.10".parse::<IpAddr>().expect("valid")
        );
        assert_eq!(allocation.server_id(), None);
    }

    #[test]
    fn binding_attaches_the_server() {
        let mut allocation = allocation();
        let server = ServerId::new();

        allocation.bind(server).expect("a free allocation binds");

        assert_eq!(allocation.server_id(), Some(server));
        assert!(!allocation.is_free());
    }

    #[test]
    fn binding_to_a_second_server_is_rejected() {
        let mut allocation = allocation();
        allocation.bind(ServerId::new()).expect("first bind");

        let error = allocation
            .bind(ServerId::new())
            .expect_err("the port already belongs to a server");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }

    #[test]
    fn binding_the_same_server_twice_is_idempotent() {
        let mut allocation = allocation();
        let server = ServerId::new();
        allocation.bind(server).expect("first bind");

        allocation
            .bind(server)
            .expect("the same server is not a conflict");

        assert_eq!(allocation.server_id(), Some(server));
    }

    #[test]
    fn releasing_frees_the_allocation() {
        let mut allocation = allocation();
        allocation.bind(ServerId::new()).expect("bind");

        allocation.release();

        assert!(allocation.is_free());
    }

    #[test]
    fn display_address_hides_the_port_when_disabled() {
        let mut allocation = allocation();

        assert_eq!(allocation.display_address(), "10.210.0.10:25565");

        allocation.set_show_port(false);

        assert_eq!(allocation.display_address(), "10.210.0.10");
    }
}
