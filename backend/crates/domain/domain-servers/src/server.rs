//! A server instance and its state machine.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};

use crate::kind::ServerKind;
use crate::owner::ServerOwner;
use crate::spec::ServerSpec;
use crate::status::ServerStatus;

/// A VM, container, or game server owned by a user or an organization and
/// hosted on a node.
///
/// The state moves only through the methods below, which enforce the
/// transition table from the `servers` spec and return
/// [`DomainError::Conflict`] when a caller asks for a transition the domain does
/// not permit. A rejected transition leaves the record untouched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    id: ServerId,
    owner: ServerOwner,
    node_id: NodeId,
    name: String,
    kind: ServerKind,
    spec: ServerSpec,
    status: ServerStatus,
    error_reason: Option<String>,
    provider_id: Option<String>,
    extras: std::collections::BTreeMap<String, String>,
}

impl Server {
    /// Build a server in [`ServerStatus::Provisioning`].
    ///
    /// Creation is the start of provisioning, so the record never exists in a
    /// state that claims an instance the node does not have yet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: ServerId,
        owner: ServerOwner,
        node_id: NodeId,
        name: String,
        kind: ServerKind,
        spec: ServerSpec,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            owner,
            node_id,
            name,
            kind,
            spec,
            status: ServerStatus::Provisioning,
            error_reason: None,
            provider_id: None,
            extras: std::collections::BTreeMap::new(),
        })
    }

    /// The server identifier.
    #[must_use]
    pub fn id(&self) -> ServerId {
        self.id
    }

    /// The user or organization that owns the server.
    #[must_use]
    pub fn owner(&self) -> ServerOwner {
        self.owner
    }

    /// Hand the server to a new owner.
    pub fn transfer_owner(&mut self, owner: ServerOwner) {
        self.owner = owner;
    }

    /// The node that hosts the instance.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The operator-facing name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What kind of instance this is.
    #[must_use]
    pub fn kind(&self) -> ServerKind {
        self.kind
    }

    /// The resources the instance was created with.
    #[must_use]
    pub fn spec(&self) -> &ServerSpec {
        &self.spec
    }

    /// The current state.
    #[must_use]
    pub fn status(&self) -> ServerStatus {
        self.status
    }

    /// Why the last operation failed, while the server is in
    /// [`ServerStatus::Error`].
    #[must_use]
    pub fn error_reason(&self) -> Option<&str> {
        self.error_reason.as_deref()
    }

    /// The identifier the node's provider gave the instance, once it exists.
    #[must_use]
    pub fn provider_id(&self) -> Option<&str> {
        self.provider_id.as_deref()
    }

    /// Provider-specific extras the instance was created with.
    #[must_use]
    pub fn extras(&self) -> &std::collections::BTreeMap<String, String> {
        &self.extras
    }

    /// Record the identifier the provider assigned.
    pub fn set_provider_id(&mut self, provider_id: Option<String>) {
        self.provider_id = provider_id;
    }

    /// Replace the provider-specific extras.
    pub fn set_extras(&mut self, extras: std::collections::BTreeMap<String, String>) {
        self.extras = extras;
    }

    /// Finish provisioning, or restart a stopped instance.
    ///
    /// `error` is deliberately not a source state: the spec permits only
    /// `provisioning → running` and `stopped → running`, so recovering from a
    /// failure is a new provisioning run, not a power operation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] from any state but `provisioning` and
    /// `stopped`.
    pub fn mark_running(&mut self) -> Result<(), DomainError> {
        match self.status {
            ServerStatus::Provisioning | ServerStatus::Stopped => {
                self.status = ServerStatus::Running;
                Ok(())
            }
            current => Err(Self::rejected(current, ServerStatus::Running)),
        }
    }

    /// Power off a running instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] from any state but `running`.
    pub fn mark_stopped(&mut self) -> Result<(), DomainError> {
        match self.status {
            ServerStatus::Running => {
                self.status = ServerStatus::Stopped;
                Ok(())
            }
            current => Err(Self::rejected(current, ServerStatus::Stopped)),
        }
    }

    /// Record a failure and why it happened.
    ///
    /// Allowed from any state but `error` itself, which already carries a
    /// reason: a second failure is a bug in the caller, not new information.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        if self.status == ServerStatus::Error {
            return;
        }

        self.status = ServerStatus::Error;
        self.error_reason = Some(reason.into());
    }

    /// Begin removing the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is already `deleting`.
    pub fn mark_deleting(&mut self) -> Result<(), DomainError> {
        if self.status == ServerStatus::Deleting {
            return Err(Self::rejected(self.status, ServerStatus::Deleting));
        }

        self.status = ServerStatus::Deleting;
        Ok(())
    }

    /// Rename the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        self.name = name;
        Ok(())
    }

    /// The conflict reported for a transition the table does not permit.
    fn rejected(from: ServerStatus, to: ServerStatus) -> DomainError {
        DomainError::conflict(format!("a {from} server cannot become {to}"))
    }
}

#[cfg(test)]
mod tests {
    use leaf_kernel::id::UserId;
    use std::str::FromStr;

    use super::*;

    fn spec() -> ServerSpec {
        ServerSpec::builder()
            .cores(2)
            .memory_mb(2048)
            .disk_gb(20)
            .image("images:ubuntu/26.04")
            .build()
            .expect("valid spec")
    }

    fn server() -> Server {
        Server::new(
            ServerId::new(),
            ServerOwner::User(UserId::new()),
            NodeId::new(),
            "web-1".to_owned(),
            ServerKind::Container,
            spec(),
        )
        .expect("valid server")
    }

    /// Moves a fresh server to `target` through the permitted transitions.
    fn drive_to(server: &mut Server, target: ServerStatus) {
        match target {
            ServerStatus::Provisioning => {}
            ServerStatus::Running => server.mark_running().expect("to running"),
            ServerStatus::Stopped => {
                server.mark_running().expect("to running");
                server.mark_stopped().expect("to stopped");
            }
            ServerStatus::Error => server.mark_failed("seeded"),
            ServerStatus::Deleting => server.mark_deleting().expect("to deleting"),
        }
    }

    #[test]
    fn record_carries_owner_node_name_kind_and_spec() {
        let server = server();

        assert_eq!(server.name(), "web-1");
        assert_eq!(server.kind(), ServerKind::Container);
        assert_eq!(server.spec(), &spec());
        assert_eq!(server.status(), ServerStatus::Provisioning);
    }

    #[test]
    fn blank_name_is_rejected() {
        let error = Server::new(
            ServerId::new(),
            ServerOwner::User(UserId::new()),
            NodeId::new(),
            "  ".to_owned(),
            ServerKind::Container,
            spec(),
        )
        .expect_err("a server needs a name");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "name"),
            "{error}"
        );
    }

    #[test]
    fn provisioning_completes() {
        let mut server = server();

        server.mark_running().expect("provisioning to running");

        assert_eq!(server.status(), ServerStatus::Running);
    }

    #[test]
    fn stop_and_restart_round_trips() {
        let mut server = server();
        server.mark_running().expect("provisioning to running");

        server.mark_stopped().expect("running to stopped");
        assert_eq!(server.status(), ServerStatus::Stopped);

        server.mark_running().expect("stopped to running");
        assert_eq!(server.status(), ServerStatus::Running);
    }

    #[test]
    fn provisioning_to_stopped_is_rejected_and_the_state_is_kept() {
        let mut server = server();

        let error = server
            .mark_stopped()
            .expect_err("provisioning cannot jump to stopped");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
        assert_eq!(server.status(), ServerStatus::Provisioning);
    }

    #[test]
    fn failure_from_any_state_carries_the_reason() {
        for start in ServerStatus::all() {
            let mut server = server();
            drive_to(&mut server, start);

            if start == ServerStatus::Error {
                // Already failed: the first reason must survive.
                assert_eq!(server.error_reason(), Some("seeded"));
                continue;
            }

            server.mark_failed("node agent timed out");

            assert_eq!(server.status(), ServerStatus::Error, "from {start}");
            assert_eq!(server.error_reason(), Some("node agent timed out"));
        }
    }

    #[test]
    fn deletion_is_allowed_from_any_state() {
        for start in ServerStatus::all() {
            if start == ServerStatus::Deleting {
                continue;
            }

            let mut server = server();
            drive_to(&mut server, start);

            server.mark_deleting().expect("deletion is always allowed");

            assert_eq!(server.status(), ServerStatus::Deleting, "from {start}");
        }
    }

    #[test]
    fn deleting_twice_is_rejected() {
        let mut server = server();
        server.mark_deleting().expect("to deleting");

        let error = server
            .mark_deleting()
            .expect_err("the server is already being removed");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }

    #[test]
    fn running_a_deleting_server_is_rejected() {
        let mut server = server();
        server.mark_deleting().expect("to deleting");

        let error = server
            .mark_running()
            .expect_err("a server being removed cannot come back");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
        assert_eq!(server.status(), ServerStatus::Deleting);
    }

    #[test]
    fn every_status_pair_matches_the_transition_table() {
        for from in ServerStatus::all() {
            for to in ServerStatus::all() {
                let mut server = server();
                drive_to(&mut server, from);

                let accepted = transition(&mut server, to);
                let expected = permitted(from, to);

                assert_eq!(
                    accepted,
                    expected,
                    "{from} -> {to} should be {}",
                    if expected { "accepted" } else { "rejected" }
                );

                if !expected {
                    assert_eq!(server.status(), from, "a rejected transition must not move");
                }
            }
        }
    }

    /// Applies `to` and reports whether the domain accepted it.
    fn transition(server: &mut Server, to: ServerStatus) -> bool {
        match to {
            ServerStatus::Running => server.mark_running().is_ok(),
            ServerStatus::Stopped => server.mark_stopped().is_ok(),
            ServerStatus::Deleting => server.mark_deleting().is_ok(),
            // Failure is infallible, so it counts as accepted unless the
            // server already failed.
            ServerStatus::Error => {
                let already = server.status() == ServerStatus::Error;
                server.mark_failed("test");
                !already
            }
            // Creation is the only way into provisioning.
            ServerStatus::Provisioning => false,
        }
    }

    /// The transition table from the `servers` spec, stated once for the
    /// exhaustive test.
    fn permitted(from: ServerStatus, to: ServerStatus) -> bool {
        match (from, to) {
            (ServerStatus::Provisioning | ServerStatus::Stopped, ServerStatus::Running)
            | (ServerStatus::Running, ServerStatus::Stopped) => true,
            (_, ServerStatus::Error | ServerStatus::Deleting) => from != to,
            _ => false,
        }
    }

    #[test]
    fn an_errored_server_cannot_be_started_directly() {
        let mut server = server();
        server.mark_failed("disk full");

        let error = server
            .mark_running()
            .expect_err("the spec has no error -> running transition");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
        assert_eq!(server.status(), ServerStatus::Error);
        assert_eq!(server.error_reason(), Some("disk full"));
    }

    #[test]
    fn blank_rename_is_rejected() {
        let mut server = server();

        let error = server.rename(" ".to_owned()).expect_err("a blank name");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "name"),
            "{error}"
        );
        assert_eq!(server.name(), "web-1");
    }

    #[test]
    fn server_round_trips_through_serde() {
        let server = server();
        let json = serde_json::to_string(&server).expect("serializes");

        assert_eq!(
            serde_json::from_str::<Server>(&json).expect("deserializes"),
            server
        );
        assert_eq!(
            ServerId::from_str(&server.id().to_string()).expect("valid"),
            server.id()
        );
    }

    #[test]
    fn organization_owned_server_carries_the_organization_and_transfers() {
        let organization = leaf_kernel::id::OrganizationId::new();
        let mut server = Server::new(
            ServerId::new(),
            ServerOwner::Organization(organization),
            NodeId::new(),
            "shared".to_owned(),
            ServerKind::Container,
            spec(),
        )
        .expect("valid server");

        assert_eq!(server.owner(), ServerOwner::Organization(organization));

        let new_owner = ServerOwner::User(UserId::new());
        server.transfer_owner(new_owner);

        assert_eq!(server.owner(), new_owner);
    }
}
