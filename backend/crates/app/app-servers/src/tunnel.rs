//! Panel tunnel wiring for server consoles and direct-session capabilities.
//!
//! Light control streams (console, files, backups, transfers, install logs,
//! events) travel through the panel tunnel. VNC and SFTP capabilities are
//! minted here for direct node sessions; their bytes never cross the panel.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use app_tunnel::{
    Origin, TunnelAction, TunnelActor, TunnelFrame, TunnelKind, TunnelOpenRequest,
    TunnelSessionHandle, TunnelSessionManager,
};
use async_trait::async_trait;
use domain_access::{PermissionSet, Role, ServerAccess};
use domain_nodes::NodePqPublicKey;
use domain_nodes::gateway::ConsoleFrame;
use domain_servers::{Server, ServerOwner};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId};
use std::sync::RwLock;

use crate::service::Actor;

/// Resolves a node's verified static post-quantum public key for tunnel opens.
#[async_trait]
pub trait NodePqKeySource: Send + Sync {
    /// Read and verify the node's published post-quantum public key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node has no published key
    /// and propagates the verifier or storage failure.
    async fn public_key(&self, node: NodeId) -> Result<NodePqPublicKey, DomainError>;
}

/// Opens and maintains the panel's direct-session control channel to a node.
#[async_trait]
pub trait DirectSessionControl: Send + Sync {
    /// Ensure the node can reach the panel's session validation responder.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure when the channel cannot be opened.
    async fn ensure(&self, node: NodeId, public_key: &NodePqPublicKey) -> Result<(), DomainError>;
}

/// The tunnel manager and node-key source installed on the server service.
pub(crate) struct TunnelRuntime {
    manager: Arc<TunnelSessionManager>,
    keys: Arc<dyn NodePqKeySource>,
}

impl TunnelRuntime {
    pub(crate) fn new(manager: Arc<TunnelSessionManager>, keys: Arc<dyn NodePqKeySource>) -> Self {
        Self { manager, keys }
    }

    pub(crate) fn manager(&self) -> &Arc<TunnelSessionManager> {
        &self.manager
    }

    pub(crate) async fn public_key(&self, node: NodeId) -> Result<NodePqPublicKey, DomainError> {
        self.keys.public_key(node).await
    }
}

/// Build the tunnel actor for `actor` on `server`, falling back to the actor's
/// ownership or administration when no resolved server access is attached.
pub(crate) fn tunnel_actor(actor: &Actor, server: &Server) -> TunnelActor {
    if let Some(access) = &actor.server_access {
        return TunnelActor::new(actor.user_id, access.clone());
    }
    let permissions = if actor.is_admin {
        PermissionSet::from_roles(&[Role::root_admin(RoleId::new())])
    } else {
        PermissionSet::empty()
    };
    let (owner_id, owner_organization) = match server.owner() {
        ServerOwner::User(owner) => (Some(owner), None),
        ServerOwner::Organization(organization) => (None, Some(organization)),
    };
    let organizations = actor
        .organizations
        .iter()
        .map(|(organization, _)| *organization)
        .collect();
    let access = ServerAccess::new(
        actor.user_id,
        permissions,
        actor.allowed_nodes.clone(),
        owner_id,
        server.node_id(),
        None,
    )
    .with_organization_owner(owner_organization, organizations);
    TunnelActor::new(actor.user_id, access)
}

/// The browser origin a request carried, parsed for tunnel origin checks.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a present origin is blank.
pub(crate) fn parse_origin(origin: Option<&str>) -> Result<Option<Origin>, DomainError> {
    origin.map(Origin::new).transpose()
}

/// One console tunnel stream carrying encoded input, output, and resize frames.
pub struct ConsoleTunnel {
    handle: TunnelSessionHandle,
    next_sequence: AtomicU64,
}

impl ConsoleTunnel {
    pub(crate) fn new(handle: TunnelSessionHandle) -> Self {
        Self {
            handle,
            next_sequence: AtomicU64::new(0),
        }
    }

    /// The panel tunnel session identifier.
    #[must_use]
    pub fn session_id(&self) -> app_tunnel::TunnelSessionId {
        self.handle.id()
    }

    /// Send one console frame to the node.
    ///
    /// # Errors
    ///
    /// Returns the tunnel's failure when the frame is refused or the stream is
    /// closed.
    pub async fn send_frame(&self, frame: ConsoleFrame) -> Result<(), DomainError> {
        let data = encode_console_frame(&frame);
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.handle
            .send_frame(TunnelFrame::new(sequence, data, false))
            .await
    }

    /// Receive the next console frame from the node.
    ///
    /// # Errors
    ///
    /// Returns the tunnel's failure or [`DomainError::Validation`] when the
    /// node sent a malformed console frame.
    pub async fn recv(&self) -> Result<Option<ConsoleFrame>, DomainError> {
        match self.handle.recv().await? {
            None => Ok(None),
            Some(frame) if frame.end() => Ok(None),
            Some(frame) => decode_console_frame(frame.data()).map(Some),
        }
    }

    /// Close the console stream and release the node attachment.
    ///
    /// # Errors
    ///
    /// Returns the tunnel's failure when the close cannot be sent.
    pub async fn close(self) -> Result<(), DomainError> {
        self.handle.close().await
    }
}

const CONSOLE_INPUT: u8 = 0x01;
const CONSOLE_OUTPUT: u8 = 0x02;
const CONSOLE_RESIZE: u8 = 0x03;
const CONSOLE_RESIZE_LEN: usize = 9;

/// Encode one console frame for the tunnel stream.
#[must_use]
pub fn encode_console_frame(frame: &ConsoleFrame) -> Vec<u8> {
    match frame {
        ConsoleFrame::Input(bytes) => tagged(CONSOLE_INPUT, bytes),
        ConsoleFrame::Output(bytes) => tagged(CONSOLE_OUTPUT, bytes),
        ConsoleFrame::Resize { columns, rows } => {
            let mut data = Vec::with_capacity(CONSOLE_RESIZE_LEN);
            data.push(CONSOLE_RESIZE);
            data.extend_from_slice(&columns.to_be_bytes());
            data.extend_from_slice(&rows.to_be_bytes());
            data
        }
    }
}

fn tagged(tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(bytes.len() + 1);
    data.push(tag);
    data.extend_from_slice(bytes);
    data
}

/// Decode one console frame from a tunnel stream chunk.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unknown tag, a malformed resize
/// frame, or an empty frame.
pub fn decode_console_frame(data: &[u8]) -> Result<ConsoleFrame, DomainError> {
    let (tag, payload) = data
        .split_first()
        .ok_or_else(|| DomainError::validation("console_frame", "empty frame"))?;
    match *tag {
        CONSOLE_INPUT => Ok(ConsoleFrame::Input(payload.to_vec())),
        CONSOLE_OUTPUT => Ok(ConsoleFrame::Output(payload.to_vec())),
        CONSOLE_RESIZE => {
            if payload.len() != 8 {
                return Err(DomainError::validation(
                    "console_frame",
                    "a resize frame carries eight bytes",
                ));
            }
            let columns = u32::from_be_bytes(payload[..4].try_into().map_err(|_| {
                DomainError::validation("console_frame", "malformed resize columns")
            })?);
            let rows =
                u32::from_be_bytes(payload[4..].try_into().map_err(|_| {
                    DomainError::validation("console_frame", "malformed resize rows")
                })?);
            Ok(ConsoleFrame::Resize { columns, rows })
        }
        other => Err(DomainError::validation(
            "console_frame",
            format!("unknown console frame tag {other}"),
        )),
    }
}

impl crate::service::ServerService {
    /// Install the tunnel manager and node-key source used by consoles and
    /// direct VNC session capabilities.
    pub fn install_tunnel(
        &self,
        manager: Arc<TunnelSessionManager>,
        keys: Arc<dyn NodePqKeySource>,
    ) {
        *self
            .tunnel
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(Arc::new(TunnelRuntime::new(manager, keys)));
    }

    /// Whether the node tunnel is wired for this service.
    #[must_use]
    pub fn tunnel_installed(&self) -> bool {
        self.tunnel
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(crate) fn tunnel_runtime(&self) -> Option<Arc<TunnelRuntime>> {
        self.tunnel
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Open a console tunnel stream for `server`, minting a console capability
    /// bound to the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when no tunnel is installed, the
    /// node key cannot be resolved, or the node refuses the stream, and the
    /// authorization or origin failures from the tunnel manager.
    pub async fn open_console_tunnel(
        &self,
        actor: Actor,
        server: &Server,
        origin: Option<String>,
    ) -> Result<ConsoleTunnel, DomainError> {
        let runtime = self
            .tunnel_runtime()
            .ok_or_else(|| DomainError::Unavailable("the node tunnel".to_owned()))?;
        let public_key = runtime.public_key(server.node_id()).await?;
        let origin = parse_origin(origin.as_deref())?;
        let request = TunnelOpenRequest::new(
            tunnel_actor(&actor, server),
            server.clone(),
            TunnelKind::Console,
            TunnelAction::Open,
            public_key,
        )
        .with_origin(origin);
        let handle = runtime.manager().open(request).await?;
        Ok(ConsoleTunnel::new(handle))
    }

    /// Install the panel-side direct-session control channel.
    pub fn install_session_control(&self, control: Arc<dyn DirectSessionControl>) {
        *self
            .session_control
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(control);
    }

    pub(crate) fn direct_session_control(&self) -> Option<Arc<dyn DirectSessionControl>> {
        self.session_control
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Serialize access to the installed tunnel runtime.
pub(crate) type TunnelSlot = RwLock<Option<Arc<TunnelRuntime>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_frames_round_trip_input_output_and_resize() {
        let cases = [
            ConsoleFrame::Input(b"ls\n".to_vec()),
            ConsoleFrame::Output(b"file\n".to_vec()),
            ConsoleFrame::Resize {
                columns: 132,
                rows: 43,
            },
        ];
        for frame in cases {
            let encoded = encode_console_frame(&frame);
            assert_eq!(decode_console_frame(&encoded).expect("decodes"), frame);
        }
        assert!(decode_console_frame(&[]).is_err());
        assert!(decode_console_frame(&[0xFF]).is_err());
        assert!(decode_console_frame(&[CONSOLE_RESIZE, 1, 2]).is_err());
    }
}
