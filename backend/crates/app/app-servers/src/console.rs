//! Console operations on an existing server: VNC keymap, VNC password, opening
//! a VNC session, and the session history.

use app_tunnel::{TunnelAction, TunnelCapabilityRequest, TunnelKind};
use domain_access::ServerPermission;
use domain_audit::{AuditEvent, AuditOutcome, FieldChange};
use domain_nodes::{InstanceRef, VncSessionInfo};
use domain_servers::{ConsoleSession, Server, ServerKind, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde_json::json;

use crate::service::{Actor, ServerService, server_audit_draft};
use crate::tunnel::{parse_origin, tunnel_actor};
use crate::vnc::{VncSessionTicket, node_vnc_endpoint};

impl ServerService {
    /// Set the server's VNC keymap, validated against the node-supported list.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Validation`] for a keymap the node does not support, and
    /// the gateway's failure when the node cannot be asked.
    pub async fn set_vnc_keymap(
        &self,
        actor: Actor,
        id: ServerId,
        keymap: String,
    ) -> Result<Server, DomainError> {
        let context = actor.audit.clone();
        actor.require_full_access()?;
        let mut server = self.get(actor, id).await?;
        let previous = server.vnc_keymap().to_owned();
        let supported = self.gateway().vnc_keymaps(server.node_id()).await?;
        if !supported.iter().any(|candidate| candidate == &keymap) {
            return Err(DomainError::validation(
                "keymap",
                format!("unsupported keymap `{keymap}`"),
            ));
        }
        server.set_vnc_keymap(keymap)?;
        self.servers.update(&server).await?;
        if let Some(change) = FieldChange::diff(
            "vnc_keymap",
            Some(json!(previous)),
            Some(json!(server.vnc_keymap())),
        ) {
            let draft = server_audit_draft(
                &context,
                AuditEvent::ServerUpdated,
                jiff::Timestamp::now(),
                &server,
                AuditOutcome::Success,
            )
            .with_changes(vec![change]);
            self.audit.append(&draft).await?;
        }
        Ok(server)
    }

    /// Set or reset the server's VNC password.
    ///
    /// The password is stored encrypted and pushed to the node when the server
    /// has a provider id, so every later VNC session requires it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Validation`] for a blank password, and the cipher or
    /// gateway failure when encryption or the node call fails.
    pub async fn set_vnc_password(
        &self,
        actor: Actor,
        id: ServerId,
        password: String,
    ) -> Result<Server, DomainError> {
        if password.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }
        let context = actor.audit.clone();
        actor.require_full_access()?;
        let mut server = self.get(actor, id).await?;
        if let Some(provider_id) = server.provider_id() {
            let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
            self.gateway()
                .set_vnc_password(server.node_id(), &instance, &password)
                .await?;
        }
        let ciphertext = self.cipher.encrypt(&password)?;
        server.set_vnc_password_ciphertext(Some(ciphertext));
        self.servers.update(&server).await?;
        let change = FieldChange::new("vnc_password", None, None)?;
        let draft = server_audit_draft(
            &context,
            AuditEvent::ServerUpdated,
            jiff::Timestamp::now(),
            &server,
            AuditOutcome::Success,
        )
        .with_changes(vec![change]);
        self.audit.append(&draft).await?;
        Ok(server)
    }

    /// Open a VNC session for a running VM, applying the stored password,
    /// recording the session, and minting a short-lived single-use capability
    /// for the node's authenticated VNC endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Validation`] when the server is not a VM or the origin is
    /// malformed, [`DomainError::Conflict`] when it is not running or has no
    /// provider id, [`DomainError::Unavailable`] when the tunnel is not wired,
    /// and the cipher or gateway failure.
    pub async fn open_vnc_session(
        &self,
        actor: Actor,
        id: ServerId,
        origin: Option<String>,
    ) -> Result<VncSessionTicket, DomainError> {
        let server = self.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::ControlConsole)?;
        let session = self.attach_vnc_for(&server).await?;
        let record = ConsoleSession::new(
            uuid::Uuid::now_v7(),
            server.id(),
            session.host.clone(),
            session.port,
            session.keymap.clone(),
            jiff::Timestamp::now(),
        )?;
        self.console_sessions.create(&record).await?;

        let runtime = self
            .tunnel_runtime()
            .ok_or_else(|| DomainError::Unavailable("the node tunnel".to_owned()))?;
        if let Some(control) = self.direct_session_control() {
            let public_key = runtime.public_key(server.node_id()).await?;
            control.ensure(server.node_id(), &public_key).await?;
        }
        let request = TunnelCapabilityRequest::new(
            tunnel_actor(&actor, &server),
            server.clone(),
            TunnelKind::Vnc,
            TunnelAction::Open,
        )
        .with_origin(parse_origin(origin.as_deref())?)
        .with_resource(session.keymap.clone())?;
        let capability = runtime.manager().issue_capability(request).await?;
        Ok(VncSessionTicket::new(
            node_vnc_endpoint(&session),
            capability.token().to_owned(),
            capability.expires_at(),
            session.keymap,
        ))
    }

    async fn attach_vnc_for(&self, server: &Server) -> Result<VncSessionInfo, DomainError> {
        if server.kind() != ServerKind::Vm {
            return Err(DomainError::validation(
                "kind",
                "a VNC session is only available for virtual machines",
            ));
        }
        if server.status() != ServerStatus::Running {
            return Err(DomainError::conflict("the virtual machine is not running"));
        }
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        let node = server.node_id();

        if let Some(ciphertext) = server.vnc_password_ciphertext().map(str::to_owned) {
            let password = self.cipher.decrypt(&ciphertext)?;
            self.gateway()
                .set_vnc_password(node, &instance, &password)
                .await?;
        }

        self.gateway()
            .open_vnc(node, &instance, server.vnc_keymap())
            .await
    }

    /// The console sessions recorded for a server, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// propagates storage failures.
    pub async fn console_sessions(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<Vec<ConsoleSession>, DomainError> {
        let server = self.get(actor, id).await?;
        self.console_sessions.list_by_server(server.id()).await
    }
}
