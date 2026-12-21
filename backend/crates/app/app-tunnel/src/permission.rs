//! Authorization for tunnel streams using the existing server access model.
//!
//! The HTTP layer resolves a [`ServerAccess`] for the server being opened; this
//! module maps each stream kind and action onto the existing server or
//! administrative permissions:
//!
//! - `console`, `vnc`: `websocket.connect` and `control.console`
//! - `file`: the matching `file.*` permission (`read`, `read_content`,
//!   `create`, `update`, `delete`, `archive`); a write/upload accepts either
//!   `file.create` or `file.update`
//! - `backup`: the matching `backup.*` permission
//! - `sftp`: `file.sftp`
//! - `events`: `activity.read`, or the administrative `log.list` permission
//! - `transfer`, `install_log`: the administrative `server update` permission,
//!   matching the existing admin-only transfer and install-log routes

use domain_access::{Permission, ServerAccess, ServerPermission};
use domain_servers::Server;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::kind::{TunnelAction, TunnelKind};

/// The authenticated user and their resolved access to the target server.
#[derive(Debug, Clone)]
pub struct TunnelActor {
    user_id: UserId,
    access: ServerAccess,
}

impl TunnelActor {
    /// Pair the authenticated user with the resolved server access.
    #[must_use]
    pub fn new(user_id: UserId, access: ServerAccess) -> Self {
        Self { user_id, access }
    }

    /// The authenticated user identifier.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The resolved access to the server being opened.
    #[must_use]
    pub fn access(&self) -> &ServerAccess {
        &self.access
    }
}

/// Authorize one tunnel stream kind and action for `actor` on `server`.
///
/// # Errors
///
/// Returns [`DomainError::NotFound`] when the server is invisible to the actor,
/// [`DomainError::Validation`] when the action does not belong to the stream
/// kind, and [`DomainError::Forbidden`] when the actor lacks the permission the
/// stream requires.
pub fn authorize(
    actor: &TunnelActor,
    _server: &Server,
    kind: TunnelKind,
    action: TunnelAction,
) -> Result<(), DomainError> {
    let access = actor.access();
    if !access.is_visible() {
        return Err(DomainError::not_found("server"));
    }
    let requirement = requirement_for(kind, action).ok_or_else(|| {
        DomainError::validation(
            "action",
            format!(
                "`{}` is not valid for the {} stream",
                action.as_str(),
                kind.as_str()
            ),
        )
    })?;
    if requirement.is_satisfied(access) {
        Ok(())
    } else {
        Err(DomainError::Forbidden)
    }
}

enum Requirement {
    All(&'static [ServerPermission]),
    Any(&'static [ServerPermission]),
    Admin(Permission),
    AnyOrAdmin {
        server_any: &'static [ServerPermission],
        admin: Permission,
    },
}

impl Requirement {
    fn is_satisfied(&self, access: &ServerAccess) -> bool {
        match self {
            Self::All(permissions) => permissions
                .iter()
                .all(|permission| access.allows(*permission)),
            Self::Any(permissions) => permissions
                .iter()
                .any(|permission| access.allows(*permission)),
            Self::Admin(permission) => access.admin_allows(*permission),
            Self::AnyOrAdmin { server_any, admin } => {
                server_any
                    .iter()
                    .any(|permission| access.allows(*permission))
                    || access.admin_allows(*admin)
            }
        }
    }
}

fn requirement_for(kind: TunnelKind, action: TunnelAction) -> Option<Requirement> {
    match kind {
        TunnelKind::Console | TunnelKind::Vnc => match action {
            TunnelAction::Open | TunnelAction::Read | TunnelAction::Write => {
                Some(Requirement::All(&[
                    ServerPermission::WebsocketConnect,
                    ServerPermission::ControlConsole,
                ]))
            }
            _ => None,
        },
        TunnelKind::File => match action {
            TunnelAction::Open | TunnelAction::Read => {
                Some(Requirement::All(&[ServerPermission::FileRead]))
            }
            TunnelAction::ReadContent => {
                Some(Requirement::All(&[ServerPermission::FileReadContent]))
            }
            TunnelAction::Create => Some(Requirement::All(&[ServerPermission::FileCreate])),
            TunnelAction::Write => Some(Requirement::Any(&[
                ServerPermission::FileCreate,
                ServerPermission::FileUpdate,
            ])),
            TunnelAction::Delete => Some(Requirement::All(&[ServerPermission::FileDelete])),
            TunnelAction::Archive => Some(Requirement::All(&[ServerPermission::FileArchive])),
            _ => None,
        },
        TunnelKind::Backup => match action {
            TunnelAction::Open | TunnelAction::Read => {
                Some(Requirement::All(&[ServerPermission::BackupRead]))
            }
            TunnelAction::Create => Some(Requirement::All(&[ServerPermission::BackupCreate])),
            TunnelAction::Delete => Some(Requirement::All(&[ServerPermission::BackupDelete])),
            TunnelAction::Download => Some(Requirement::All(&[ServerPermission::BackupDownload])),
            TunnelAction::Restore => Some(Requirement::All(&[ServerPermission::BackupRestore])),
            _ => None,
        },
        TunnelKind::Sftp => match action {
            TunnelAction::Open
            | TunnelAction::Read
            | TunnelAction::Write
            | TunnelAction::Create
            | TunnelAction::Delete
            | TunnelAction::Archive => Some(Requirement::All(&[ServerPermission::FileSftp])),
            _ => None,
        },
        TunnelKind::Events => match action {
            TunnelAction::Open | TunnelAction::Read => Some(Requirement::AnyOrAdmin {
                server_any: &[ServerPermission::ActivityRead],
                admin: Permission::LogList,
            }),
            _ => None,
        },
        TunnelKind::Transfer => match action {
            TunnelAction::Open | TunnelAction::Cancel => {
                Some(Requirement::Admin(Permission::ServerUpdate))
            }
            _ => None,
        },
        TunnelKind::InstallLog => match action {
            TunnelAction::Open | TunnelAction::Read => {
                Some(Requirement::Admin(Permission::ServerUpdate))
            }
            _ => None,
        },
    }
}
