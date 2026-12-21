//! Allocating and releasing the network addresses a server holds.

#[cfg(feature = "fakes")]
use std::sync::Mutex;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

/// One address assigned to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAddress {
    /// The address in text form; a router allocation holds the prefix CIDR.
    pub address: String,
    /// The pool the address belongs to, when any.
    pub pool_id: Option<String>,
    /// Whether it is the server's primary IPv4 address.
    pub primary: bool,
    /// Whether the address is IPv6.
    pub ipv6: bool,
    /// Whether the allocation is a delegated IPv6 router prefix.
    pub router: bool,
}

/// Allocates addresses from the node's pools and subnets for a server.
#[async_trait]
pub trait ServerAddressAllocator: Send + Sync {
    /// Allocate an IPv4 address and, when `ipv6` is set, an IPv6 address for a
    /// new server on the node.
    ///
    /// A node without pools yields no addresses. A node whose pools are
    /// exhausted returns [`DomainError::Conflict`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the pool or subnet is exhausted.
    async fn allocate(
        &self,
        node: NodeId,
        server: ServerId,
        actor: UserId,
        ipv6: bool,
    ) -> Result<Vec<ServerAddress>, DomainError>;

    /// Release every address a server holds.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn release(&self, server: ServerId, actor: UserId) -> Result<(), DomainError>;

    /// The addresses a server currently holds.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn list(&self, server: ServerId) -> Result<Vec<ServerAddress>, DomainError>;
}

#[cfg(feature = "fakes")]
#[derive(Debug, Default)]
pub struct FakeAddressAllocator {
    assigned: Mutex<Vec<(ServerId, ServerAddress)>>,
    refusal: Mutex<Option<String>>,
}

#[cfg(feature = "fakes")]
impl FakeAddressAllocator {
    /// An allocator that always succeeds.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An allocator that refuses every allocation with a conflict.
    ///
    /// # Panics
    ///
    /// Panics only if the internal mutex is poisoned, which would mean another
    /// test panicked while holding it.
    #[must_use]
    pub fn refusing(reason: &str) -> Self {
        let allocator = Self::default();
        *allocator
            .refusal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reason.to_owned());
        allocator
    }

    /// Record a delegated IPv6 router prefix for a server, replacing any prior
    /// router prefix on that server.
    ///
    /// # Panics
    ///
    /// Panics only if the internal mutex is poisoned, which would mean another
    /// test panicked while holding it.
    pub fn set_router_prefix(&self, server: ServerId, prefix: &str) {
        let mut assigned = self
            .assigned
            .lock()
            .expect("the assignment lock is not poisoned");
        assigned.retain(|(holder, address)| !(*holder == server && address.router));
        assigned.push((
            server,
            ServerAddress {
                address: prefix.to_owned(),
                pool_id: None,
                primary: false,
                ipv6: true,
                router: true,
            },
        ));
    }
}

#[cfg(feature = "fakes")]
#[async_trait]
impl ServerAddressAllocator for FakeAddressAllocator {
    async fn allocate(
        &self,
        _node: NodeId,
        server: ServerId,
        _actor: UserId,
        ipv6: bool,
    ) -> Result<Vec<ServerAddress>, DomainError> {
        if let Some(reason) = self
            .refusal
            .lock()
            .expect("the refusal lock is not poisoned")
            .clone()
        {
            return Err(DomainError::conflict(reason));
        }

        let mut assigned = self
            .assigned
            .lock()
            .expect("the assignment lock is not poisoned");
        let already_has_v4 = assigned
            .iter()
            .any(|(holder, address)| *holder == server && !address.ipv6);
        let mut allocated = Vec::new();
        if !already_has_v4 {
            let address = ServerAddress {
                address: "198.51.100.10".to_owned(),
                pool_id: Some("pool".to_owned()),
                primary: true,
                ipv6: false,
                router: false,
            };
            assigned.push((server, address.clone()));
            allocated.push(address);
        }
        if ipv6 {
            let address = ServerAddress {
                address: "2001:db8::10".to_owned(),
                pool_id: None,
                primary: false,
                ipv6: true,
                router: false,
            };
            assigned.push((server, address.clone()));
            allocated.push(address);
        }
        Ok(allocated)
    }

    async fn release(&self, server: ServerId, _actor: UserId) -> Result<(), DomainError> {
        self.assigned
            .lock()
            .expect("the assignment lock is not poisoned")
            .retain(|(holder, _)| *holder != server);
        Ok(())
    }

    async fn list(&self, server: ServerId) -> Result<Vec<ServerAddress>, DomainError> {
        Ok(self
            .assigned
            .lock()
            .expect("the assignment lock is not poisoned")
            .iter()
            .filter(|(holder, _)| *holder == server)
            .map(|(_, address)| address.clone())
            .collect())
    }
}
