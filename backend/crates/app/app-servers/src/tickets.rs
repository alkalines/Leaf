//! Data-port ticket handoff: ask the node for a short-lived ticket and answer
//! the browser the node's own data URL when the node's relay policy allows it.

use std::sync::Arc;

use domain_nodes::gateway::NodeGatewayParity;
use domain_nodes::{DataPortTicket, FileTicketAction, RelayPolicy};
use domain_servers::Server;
use leaf_kernel::error::DomainError;

use crate::service::ServerService;

impl ServerService {
    /// Ask the node for a console or VNC ticket when direct access is allowed.
    ///
    /// Returns `None` when the node's policy is `always` or when a fallback
    /// node cannot mint a ticket, so the caller relays through the panel.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the policy is `never` and the
    /// node cannot mint a ticket, and propagates storage failures.
    pub async fn console_ticket_handoff(
        &self,
        server: &Server,
        vnc: bool,
    ) -> Result<Option<DataPortTicket>, DomainError> {
        let Some((node, provider_id, policy)) = self.direct_target(server).await? else {
            return Ok(None);
        };
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        match parity.console_ticket(node, &provider_id, vnc).await {
            Ok(ticket) => Ok(Some(ticket)),
            Err(error) if policy == RelayPolicy::Never => Err(DomainError::unavailable(format!(
                "the node data endpoint refused the console ticket: {error}"
            ))),
            Err(_) => Ok(None),
        }
    }

    /// Ask the node for a file transfer ticket when direct access is allowed.
    ///
    /// Returns `None` when the node's policy is `always` or when a fallback
    /// node cannot mint a ticket, so the caller falls back to the panel route.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the policy is `never` and the
    /// node cannot mint a ticket, and propagates storage failures.
    pub async fn file_ticket_handoff(
        &self,
        server: &Server,
        action: FileTicketAction,
        path: &str,
    ) -> Result<Option<DataPortTicket>, DomainError> {
        let Some((node, provider_id, policy)) = self.direct_target(server).await? else {
            return Ok(None);
        };
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        match parity.file_ticket(node, &provider_id, action, path).await {
            Ok(ticket) => Ok(Some(ticket)),
            Err(error) if policy == RelayPolicy::Never => Err(DomainError::unavailable(format!(
                "the node data endpoint refused the file ticket: {error}"
            ))),
            Err(_) => Ok(None),
        }
    }
    async fn direct_target(
        &self,
        server: &Server,
    ) -> Result<Option<(leaf_kernel::id::NodeId, String, RelayPolicy)>, DomainError> {
        let Some(node) = self.nodes.find_by_id(server.node_id()).await? else {
            return Ok(None);
        };
        let endpoint = node.data_endpoint();
        if endpoint.public_base_url.trim().is_empty()
            || endpoint.relay_policy == RelayPolicy::Always
        {
            return Ok(None);
        }
        let Some(provider_id) = server.provider_id() else {
            return Ok(None);
        };
        Ok(Some((
            server.node_id(),
            provider_id.to_owned(),
            endpoint.relay_policy,
        )))
    }

    /// Whether the node's relay policy forbids relaying through the panel.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn refuses_relay(&self, server: &Server) -> Result<bool, DomainError> {
        let Some(node) = self.nodes.find_by_id(server.node_id()).await? else {
            return Ok(false);
        };
        Ok(node.data_endpoint().relay_policy == RelayPolicy::Never)
    }
}
