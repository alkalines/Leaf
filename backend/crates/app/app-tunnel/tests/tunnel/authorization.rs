//! Per-stream and per-action authorization tests.

use crate::common::{
    Fixture, admin_actor, owner_actor, request, server_on, stranger_actor, subuser_actor,
};
use app_tunnel::{TunnelAction, TunnelKind, authorize};
use domain_access::{Permission, ServerPermission};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

fn assert_forbidden(result: Result<(), DomainError>) {
    assert_eq!(result.err(), Some(DomainError::Forbidden));
}

#[test]
fn owner_is_allowed_every_server_permission_stream() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let actor = owner_actor(owner, node);

    for (kind, action) in [
        (TunnelKind::Console, TunnelAction::Open),
        (TunnelKind::Vnc, TunnelAction::Open),
        (TunnelKind::File, TunnelAction::Read),
        (TunnelKind::File, TunnelAction::Write),
        (TunnelKind::Backup, TunnelAction::Create),
        (TunnelKind::Sftp, TunnelAction::Open),
        (TunnelKind::Events, TunnelAction::Open),
    ] {
        assert_eq!(
            authorize(&actor, &server, kind, action),
            Ok(()),
            "the owner must be allowed {kind:?}/{action:?}"
        );
    }
}

#[test]
fn console_and_vnc_require_control_console() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let reader = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);
    let console = subuser_actor(
        UserId::new(),
        owner,
        node,
        &[ServerPermission::ControlConsole],
    );
    let viewer = admin_actor(UserId::new(), owner, node, &[Permission::ServerView]);

    for kind in [TunnelKind::Console, TunnelKind::Vnc] {
        assert_forbidden(authorize(&reader, &server, kind, TunnelAction::Open));
        assert_forbidden(authorize(&viewer, &server, kind, TunnelAction::Open));
        assert_eq!(
            authorize(&console, &server, kind, TunnelAction::Open),
            Ok(()),
            "ControlConsole must authorize {kind:?}"
        );
    }
}

#[test]
fn file_actions_map_to_the_existing_file_permissions() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let unrelated = subuser_actor(UserId::new(), owner, node, &[ServerPermission::BackupRead]);

    let cases = [
        (TunnelAction::Open, ServerPermission::FileRead),
        (TunnelAction::Read, ServerPermission::FileRead),
        (TunnelAction::ReadContent, ServerPermission::FileReadContent),
        (TunnelAction::Create, ServerPermission::FileCreate),
        (TunnelAction::Delete, ServerPermission::FileDelete),
        (TunnelAction::Archive, ServerPermission::FileArchive),
    ];

    for (action, permission) in cases {
        let allowed = subuser_actor(UserId::new(), owner, node, &[permission]);
        assert_eq!(
            authorize(&allowed, &server, TunnelKind::File, action),
            Ok(()),
            "{permission} must authorize file/{action:?}"
        );
        assert_forbidden(authorize(&unrelated, &server, TunnelKind::File, action));
    }

    let updater = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileUpdate]);
    let creator = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileCreate]);
    let reader = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    assert_eq!(
        authorize(&updater, &server, TunnelKind::File, TunnelAction::Write),
        Ok(())
    );
    assert_eq!(
        authorize(&creator, &server, TunnelKind::File, TunnelAction::Write),
        Ok(())
    );
    assert_forbidden(authorize(
        &reader,
        &server,
        TunnelKind::File,
        TunnelAction::Write,
    ));
}

#[test]
fn backup_actions_map_to_the_existing_backup_permissions() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let unrelated = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    let cases = [
        (TunnelAction::Open, ServerPermission::BackupRead),
        (TunnelAction::Read, ServerPermission::BackupRead),
        (TunnelAction::Create, ServerPermission::BackupCreate),
        (TunnelAction::Delete, ServerPermission::BackupDelete),
        (TunnelAction::Download, ServerPermission::BackupDownload),
        (TunnelAction::Restore, ServerPermission::BackupRestore),
    ];

    for (action, permission) in cases {
        let allowed = subuser_actor(UserId::new(), owner, node, &[permission]);
        assert_eq!(
            authorize(&allowed, &server, TunnelKind::Backup, action),
            Ok(()),
            "{permission} must authorize backup/{action:?}"
        );
        assert_forbidden(authorize(&unrelated, &server, TunnelKind::Backup, action));
    }
}

#[test]
fn sftp_requires_file_sftp() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let sftp = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileSftp]);
    let reader = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    assert_eq!(
        authorize(&sftp, &server, TunnelKind::Sftp, TunnelAction::Open),
        Ok(())
    );
    assert_forbidden(authorize(
        &reader,
        &server,
        TunnelKind::Sftp,
        TunnelAction::Open,
    ));
}

#[test]
fn events_require_activity_read_or_admin_log_access() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let reader = subuser_actor(
        UserId::new(),
        owner,
        node,
        &[ServerPermission::ActivityRead],
    );
    let log_admin = admin_actor(
        UserId::new(),
        owner,
        node,
        &[Permission::ServerView, Permission::LogList],
    );
    let denied = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    assert_eq!(
        authorize(&reader, &server, TunnelKind::Events, TunnelAction::Open),
        Ok(())
    );
    assert_eq!(
        authorize(&log_admin, &server, TunnelKind::Events, TunnelAction::Open),
        Ok(())
    );
    assert_forbidden(authorize(
        &denied,
        &server,
        TunnelKind::Events,
        TunnelAction::Open,
    ));
}

#[test]
fn transfer_and_install_logs_require_server_update_admin_access() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let owner_actor = owner_actor(owner, node);
    let admin = admin_actor(UserId::new(), owner, node, &[Permission::ServerUpdate]);
    let viewer = admin_actor(UserId::new(), owner, node, &[Permission::ServerView]);

    for kind in [TunnelKind::Transfer, TunnelKind::InstallLog] {
        assert_forbidden(authorize(&owner_actor, &server, kind, TunnelAction::Open));
        assert_forbidden(authorize(&viewer, &server, kind, TunnelAction::Open));
        assert_eq!(
            authorize(&admin, &server, kind, TunnelAction::Open),
            Ok(()),
            "ServerUpdate admin must authorize {kind:?}"
        );
    }
}

#[test]
fn an_action_that_does_not_belong_to_the_kind_is_refused() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let actor = owner_actor(owner, node);

    let error = authorize(&actor, &server, TunnelKind::Console, TunnelAction::Delete)
        .expect_err("delete is not a console action");

    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "action"),
        "unexpected error: {error}"
    );
}

#[test]
fn an_invisible_server_is_reported_as_not_found() {
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let stranger = stranger_actor(UserId::new(), owner, node);

    let error = authorize(&stranger, &server, TunnelKind::Console, TunnelAction::Open)
        .expect_err("a stranger cannot see the server");

    assert_eq!(error, DomainError::not_found("server"));
}

#[tokio::test]
async fn unauthorized_open_refuses_before_any_node_stream_or_capability() {
    let fixture = Fixture::new();
    let owner = UserId::new();
    let node = NodeId::new();
    let server = server_on(node, owner, "leaf-abc");
    let reader = subuser_actor(UserId::new(), owner, node, &[ServerPermission::FileRead]);

    let error = fixture
        .manager
        .open(request(
            reader,
            &server,
            TunnelKind::Console,
            TunnelAction::Open,
        ))
        .await
        .expect_err("console needs ControlConsole");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.transport.open_count(), 0);
    assert_eq!(fixture.signer.sign_count(), 0);
    assert_eq!(fixture.manager.active_sessions(), Vec::new());
}
