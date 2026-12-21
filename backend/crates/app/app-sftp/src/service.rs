//! Opening an SFTP session on the panel and validating the login the node
//! consults the panel about.
//!
//! The panel authenticates the caller, authorizes the server, mints a
//! short-lived single-use capability through the tunnel session manager, and
//! returns the node's SFTP endpoint. The node verifies the capability with
//! public material only and asks the panel, over the authenticated node
//! channel, whether the login account holds `file.sftp` on the server bound to
//! the capability. SFTP bytes never pass through the panel.

use std::sync::Arc;

use app_tunnel::{
    Origin, TunnelAction, TunnelActor, TunnelCapabilityRequest, TunnelKind, TunnelSessionManager,
    authorize,
};
use domain_nodes::{Node, NodeRepository};
use domain_servers::{Server, ServerRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{NodeId, ServerId, UserId};

use crate::access::SftpAccessResolver;
use crate::account::{SftpAccount, SftpLoginName};
use crate::auth::SftpAuthenticator;
use crate::endpoint::SftpEndpoint;
use crate::grant::SftpSessionGrant;

/// One login the node asks the panel to validate over the authenticated node
/// channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpLoginCheck {
    capability_id: String,
    username: String,
    instance: GrantInstance,
}

impl SftpLoginCheck {
    /// Build a login check for a capability bound to `instance`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the capability id or username
    /// is blank.
    pub fn new(
        capability_id: impl Into<String>,
        username: impl Into<String>,
        instance: GrantInstance,
    ) -> Result<Self, DomainError> {
        let capability_id = capability_id.into();
        if capability_id.trim().is_empty() {
            return Err(DomainError::validation(
                "capability_id",
                "must not be blank",
            ));
        }
        let username = username.into();
        if username.trim().is_empty() {
            return Err(DomainError::validation("username", "must not be blank"));
        }
        Ok(Self {
            capability_id,
            username,
            instance,
        })
    }

    /// The capability id the node verified before consulting the panel.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// The SFTP login name the client presented.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The instance binding the node read from the verified capability.
    #[must_use]
    pub fn instance(&self) -> &GrantInstance {
        &self.instance
    }
}

/// The panel's answer to a node's login check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpLoginDecision {
    allowed: bool,
    user_id: Option<UserId>,
    server_id: Option<ServerId>,
    reason: Option<String>,
}

impl SftpLoginDecision {
    /// Allow the login for `user_id` on `server_id`.
    #[must_use]
    pub fn allowed(user_id: UserId, server_id: ServerId) -> Self {
        Self {
            allowed: true,
            user_id: Some(user_id),
            server_id: Some(server_id),
            reason: None,
        }
    }

    /// Refuse the login with a short reason the node records in its audit log.
    #[must_use]
    pub fn denied(reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            user_id: None,
            server_id: None,
            reason: Some(reason.into()),
        }
    }

    /// Whether the login is allowed.
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        self.allowed
    }

    /// The user the login belongs to, when allowed.
    #[must_use]
    pub fn user_id(&self) -> Option<UserId> {
        self.user_id
    }

    /// The server the login reaches, when allowed.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// Why the login was refused, when denied.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// Opens SFTP sessions for panel users and validates the logins nodes consult
/// the panel about.
pub struct SftpSessionService {
    authenticator: Arc<dyn SftpAuthenticator>,
    servers: Arc<dyn ServerRepository>,
    access: Arc<dyn SftpAccessResolver>,
    nodes: Arc<dyn NodeRepository>,
    tunnel: Arc<TunnelSessionManager>,
}

impl SftpSessionService {
    /// Build the service over its ports and the tunnel session manager that
    /// mints and tracks direct-session capabilities.
    #[must_use]
    pub fn new(
        authenticator: Arc<dyn SftpAuthenticator>,
        servers: Arc<dyn ServerRepository>,
        access: Arc<dyn SftpAccessResolver>,
        nodes: Arc<dyn NodeRepository>,
        tunnel: Arc<TunnelSessionManager>,
    ) -> Self {
        Self {
            authenticator,
            servers,
            access,
            nodes,
            tunnel,
        }
    }

    /// Authorize an authenticated panel user's SFTP session on `server_id`,
    /// mint its single-use capability, and return the node's SFTP endpoint.
    ///
    /// `user_id` comes from the verified panel session, never the request. The
    /// tunnel session manager checks the origin, the user's `file.sftp`
    /// permission, the open rate limit, and the server's instance binding
    /// before signing the capability.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// an unknown node, [`DomainError::Forbidden`] for a foreign origin or a
    /// missing `file.sftp` permission, [`DomainError::Conflict`] when the
    /// server has no instance, [`DomainError::RateLimited`] when the open
    /// allowance is exhausted, and the signing failure when the capability
    /// cannot be minted.
    pub async fn open_session(
        &self,
        user_id: UserId,
        server_id: ServerId,
        origin: Option<Origin>,
    ) -> Result<SftpSessionGrant, DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access.access_for(user_id, &server).await?;
        let node = self
            .nodes
            .find_by_id(server.node_id())
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let endpoint = node_endpoint(&node)?;

        let actor = TunnelActor::new(user_id, access);
        let request = TunnelCapabilityRequest::new(
            actor,
            server.clone(),
            TunnelKind::Sftp,
            TunnelAction::Open,
        )
        .with_origin(origin);
        let capability = self.tunnel.issue_capability(request).await?;

        let username = SftpLoginName::new(SftpAccount::for_user(user_id), server.id());
        Ok(SftpSessionGrant::new(
            node.id(),
            endpoint,
            username,
            capability.token().to_owned(),
            capability.capability_id().to_owned(),
            capability.expires_at(),
        ))
    }

    /// Validate one SFTP login the node asks the panel to check over the
    /// authenticated node channel.
    ///
    /// The node has already verified the capability with public material and
    /// names the node it belongs to. The panel confirms the capability is still
    /// active and bound to the claimed instance, resolves the login account,
    /// and checks the account's `file.sftp` permission on the server the login
    /// names.
    ///
    /// # Errors
    ///
    /// Propagates storage failures; refusals are returned as a denied
    /// [`SftpLoginDecision`] so the node can record the reason.
    pub async fn validate_login(
        &self,
        node_id: NodeId,
        check: &SftpLoginCheck,
    ) -> Result<SftpLoginDecision, DomainError> {
        if self
            .tunnel
            .validate_direct_session(
                check.capability_id(),
                TunnelKind::Sftp,
                Some(check.instance()),
            )
            .is_err()
        {
            return Ok(SftpLoginDecision::denied("the capability is not active"));
        }

        let Ok(login) = SftpLoginName::parse(check.username()) else {
            return Ok(SftpLoginDecision::denied("malformed SFTP login name"));
        };

        let identity = match self.authenticator.authenticate(login.account()).await {
            Ok(identity) => identity,
            Err(DomainError::Forbidden | DomainError::NotFound { .. }) => {
                return Ok(SftpLoginDecision::denied("unknown SFTP account"));
            }
            Err(error) => return Err(error),
        };

        let Some(server) = self.servers.find_by_id(login.server_id()).await? else {
            return Ok(SftpLoginDecision::denied("unknown server"));
        };
        if server.node_id() != node_id {
            return Ok(SftpLoginDecision::denied("the server is not on this node"));
        }
        if !instance_matches(&server, check.instance()) {
            return Ok(SftpLoginDecision::denied(
                "the capability is not bound to this server",
            ));
        }

        let access = match self.access.access_for(identity.user_id(), &server).await {
            Ok(access) => access,
            Err(DomainError::NotFound { .. }) => {
                return Ok(SftpLoginDecision::denied("the server is not accessible"));
            }
            Err(error) => return Err(error),
        };

        match authorize(
            &TunnelActor::new(identity.user_id(), access),
            &server,
            TunnelKind::Sftp,
            TunnelAction::Open,
        ) {
            Ok(()) => Ok(SftpLoginDecision::allowed(identity.user_id(), server.id())),
            Err(DomainError::Forbidden) => {
                Ok(SftpLoginDecision::denied("the user lacks file.sftp"))
            }
            Err(DomainError::NotFound { .. }) => {
                Ok(SftpLoginDecision::denied("the server is not accessible"))
            }
            Err(error) => Err(error),
        }
    }

    async fn load_server(&self, server_id: ServerId) -> Result<Server, DomainError> {
        self.servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))
    }
}

/// Whether `server` is the instance the capability was minted for.
fn instance_matches(server: &Server, instance: &GrantInstance) -> bool {
    server.provider_id() == Some(instance.id()) && server.kind().as_str() == instance.kind()
}

/// The node's advertised SFTP endpoint: its alias when set, otherwise the
/// node's hostname, on the configured SFTP port.
fn node_endpoint(node: &Node) -> Result<SftpEndpoint, DomainError> {
    let host = node.sftp_alias().unwrap_or_else(|| node.hostname());
    SftpEndpoint::new(host, node.daemon_sftp_port())
}
