use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use uuid::Uuid;

use super::*;
use crate::advanced::{
    BootDevice, CdRomSlot, CpuMode, DiskCacheMode, IoMode, NumaConfig, OvercommitRatio,
};
use crate::bandwidth::{BandwidthLimitGb, SpeedCapMbps, SpeedCaps};
use crate::kind::ServerKind;
use crate::shutdown::SelfShutdown;
use crate::spec::ServerSpec;
use crate::status::ServerStatus;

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
        ServerStatus::Suspended => {
            server.mark_running().expect("to running");
            server.suspend().expect("to suspended");
        }
        ServerStatus::Error => server.mark_failed("seeded"),
        ServerStatus::Deleting => server.mark_deleting().expect("to deleting"),
        ServerStatus::Rebuilding => {
            server.mark_running().expect("to running");
            server.begin_rebuild(true).expect("to rebuilding");
        }
        ServerStatus::Cloning => {
            server.mark_running().expect("to running");
            server.begin_clone().expect("to cloning");
        }
        ServerStatus::Migrating => {
            server.mark_running().expect("to running");
            server.begin_migrate(NodeId::new()).expect("to migrating");
        }
        ServerStatus::Resizing => {
            server.mark_running().expect("to running");
            server.begin_resize().expect("to resizing");
        }
        ServerStatus::Rescuing => {
            server.mark_running().expect("to running");
            server
                .enable_rescue("secret".to_owned())
                .expect("to rescuing");
        }
        ServerStatus::Installing => server.start_install().expect("to installing"),
        ServerStatus::InstallFailed => {
            server.start_install().expect("to installing");
            server.fail_install("seeded").expect("to install failed");
        }
        ServerStatus::ReinstallFailed => {
            server.mark_running().expect("to running");
            server.start_install().expect("to installing");
            server.fail_install("seeded").expect("to reinstall failed");
        }
        ServerStatus::RestoringBackup => {
            server.mark_running().expect("to running");
            server.begin_restore().expect("to restoring");
        }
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
fn new_server_carries_parity_defaults() {
    let server = server();

    assert_eq!(server.hostname(), None);
    assert_eq!(server.template_id(), None);
    assert_eq!(server.iso_id(), None);
    assert_eq!(server.notes(), "");
    assert!(server.tags().is_empty());
    assert!(!server.is_locked());
    assert!(!server.rescue_enabled());
    assert!(!server.is_suspended());
    assert!(server.bandwidth_limit().is_unlimited());
    assert_eq!(server.bandwidth_usage().used_bytes(), 0);
    assert!(server.speed_caps().upload().is_unlimited());
    assert_eq!(server.plan_id(), None);
    assert_eq!(server.reinstall_limit(), 0);
    assert_eq!(server.reinstall_count(), 0);
    assert_eq!(server.self_shutdown(), None);
    assert_eq!(server.advanced().boot_order(), &[BootDevice::Disk]);
    assert_eq!(server.advanced().cpu_mode(), &CpuMode::HostModel);
    assert!(server.advanced().mac_anti_spoofing());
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
        ServerStatus::Running if server.status() == ServerStatus::Installing => {
            server.finish_install().is_ok()
        }
        ServerStatus::Running => server.mark_running().is_ok(),
        ServerStatus::Stopped => server.mark_stopped().is_ok(),
        ServerStatus::Suspended => server.suspend().is_ok(),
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
        ServerStatus::Rebuilding => server.begin_rebuild(true).is_ok(),
        ServerStatus::Cloning => server.begin_clone().is_ok(),
        ServerStatus::Migrating => server.begin_migrate(NodeId::new()).is_ok(),
        ServerStatus::Resizing => server.begin_resize().is_ok(),
        ServerStatus::Rescuing => server.enable_rescue("secret".to_owned()).is_ok(),
        ServerStatus::Installing => server.start_install().is_ok(),
        ServerStatus::InstallFailed => {
            server.status() == ServerStatus::Installing
                && server.previous_status().is_none()
                && server.fail_install("test").is_ok()
        }
        ServerStatus::ReinstallFailed => {
            server.status() == ServerStatus::Installing
                && server.previous_status().is_some()
                && server.fail_install("test").is_ok()
        }
        ServerStatus::RestoringBackup => server.begin_restore().is_ok(),
    }
}
/// The transition table, stated once for the exhaustive test.
#[expect(
    clippy::match_same_arms,
    reason = "the table states each permitted transition group separately"
)]
fn permitted(from: ServerStatus, to: ServerStatus) -> bool {
    match (from, to) {
        (_, ServerStatus::Error | ServerStatus::Deleting) => from != to,
        (_, ServerStatus::Suspended) => from != ServerStatus::Deleting,
        (
            ServerStatus::Provisioning
            | ServerStatus::Running
            | ServerStatus::Stopped
            | ServerStatus::Suspended,
            ServerStatus::Installing,
        )
        | (ServerStatus::Installing, ServerStatus::Running | ServerStatus::InstallFailed) => true,
        (ServerStatus::Provisioning | ServerStatus::Stopped, ServerStatus::Running)
        | (ServerStatus::Running, ServerStatus::Stopped)
        | (
            ServerStatus::Running
            | ServerStatus::Stopped
            | ServerStatus::Suspended
            | ServerStatus::Error,
            ServerStatus::Rebuilding,
        )
        | (
            ServerStatus::Running | ServerStatus::Stopped,
            ServerStatus::Cloning
            | ServerStatus::Migrating
            | ServerStatus::Resizing
            | ServerStatus::Rescuing
            | ServerStatus::RestoringBackup,
        ) => true,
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
    let mut server = server();
    server.set_notes("database primary".to_owned());
    server.set_tags(["prod".to_owned()]).expect("valid tag");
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
fn rebuild_enters_rebuilding_and_returns_to_running() {
    let mut server = server();
    server.mark_running().expect("running");

    server.begin_rebuild(false).expect("rebuild begins");
    assert_eq!(server.status(), ServerStatus::Rebuilding);
    assert_eq!(server.reinstall_count(), 1);

    server.complete_operation().expect("rebuild completes");
    assert_eq!(server.status(), ServerStatus::Running);
}

#[test]
fn rebuild_failure_records_the_reason() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_rebuild(false).expect("rebuild begins");

    server.mark_failed("template missing on node");

    assert_eq!(server.status(), ServerStatus::Error);
    assert_eq!(server.error_reason(), Some("template missing on node"));
    assert_eq!(server.previous_status(), None);
}

#[test]
fn rebuild_while_migrating_is_refused() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_migrate(NodeId::new()).expect("migrating");

    let error = server
        .begin_rebuild(true)
        .expect_err("a migrating server cannot rebuild");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(server.status(), ServerStatus::Migrating);
}

#[test]
fn rebuild_while_provisioning_or_deleting_is_refused() {
    let mut provisioning = server();
    assert!(matches!(
        provisioning.begin_rebuild(true),
        Err(DomainError::Conflict(_))
    ));

    let mut deleting = server();
    deleting.mark_deleting().expect("deleting");
    assert!(matches!(
        deleting.begin_rebuild(true),
        Err(DomainError::Conflict(_))
    ));
}

#[test]
fn reinstall_limit_blocks_users_but_not_admins() {
    let mut server = server();
    server.mark_running().expect("running");
    server.set_reinstall_limit(2);

    server.begin_rebuild(false).expect("first rebuild");
    server.complete_operation().expect("complete");
    server.begin_rebuild(false).expect("second rebuild");
    server.complete_operation().expect("complete");

    let error = server
        .begin_rebuild(false)
        .expect_err("limit reached for a user");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(server.status(), ServerStatus::Running);

    server
        .begin_rebuild(true)
        .expect("an administrator rebuilds past the limit");
    assert_eq!(server.reinstall_count(), 3);
}

#[test]
fn reinstall_limit_default_is_unlimited() {
    let mut server = server();
    server.mark_running().expect("running");

    for _ in 0..5 {
        server.begin_rebuild(false).expect("unlimited rebuilds");
        server.complete_operation().expect("complete");
    }

    assert_eq!(server.reinstall_count(), 5);
}

#[test]
fn admin_resets_the_reinstall_counter() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_rebuild(false).expect("rebuild");
    server.complete_operation().expect("complete");

    server.reset_reinstall_count();

    assert_eq!(server.reinstall_count(), 0);
}

#[test]
fn rescue_blocks_rebuild_and_clone() {
    let mut server = server();
    server.mark_running().expect("running");
    server.enable_rescue("secret".to_owned()).expect("rescue");

    assert_eq!(server.status(), ServerStatus::Rescuing);
    assert!(server.rescue_enabled());
    assert_eq!(server.rescue_password(), Some("secret"));

    server.complete_operation().expect("rescue boot completes");
    assert_eq!(server.status(), ServerStatus::Running);

    let rebuild = server
        .begin_rebuild(true)
        .expect_err("rescue blocks rebuild");
    assert!(matches!(rebuild, DomainError::Conflict(_)));

    let clone = server.begin_clone().expect_err("rescue blocks clone");
    assert!(matches!(clone, DomainError::Conflict(_)));
}

#[test]
fn disable_rescue_clears_the_flag() {
    let mut server = server();
    server.mark_running().expect("running");
    server.enable_rescue("secret".to_owned()).expect("rescue");
    server.complete_operation().expect("rescue boot completes");

    server.disable_rescue().expect("disable");

    assert!(!server.rescue_enabled());
    assert_eq!(server.rescue_password(), None);
    assert_eq!(server.status(), ServerStatus::Running);
}

#[test]
fn rescue_requires_a_password() {
    let mut server = server();
    server.mark_running().expect("running");

    let error = server
        .enable_rescue(" ".to_owned())
        .expect_err("blank password");
    assert!(matches!(error, DomainError::Validation { field, .. } if field == "rescue_password"));
}

#[test]
fn lock_blocks_power_and_self_shutdown() {
    let mut server = server();
    server.mark_running().expect("running");
    server.lock();

    assert!(server.is_locked());
    assert!(matches!(
        server.mark_stopped(),
        Err(DomainError::Conflict(_))
    ));
    assert!(matches!(
        server.set_self_shutdown(Some(SelfShutdown::new(2, 0).expect("valid"))),
        Err(DomainError::Conflict(_))
    ));
    assert_eq!(server.status(), ServerStatus::Running);

    server.unlock();
    server.mark_stopped().expect("unlocked stop succeeds");
}

#[test]
fn locked_server_remains_readable() {
    let mut server = server();
    server.lock();

    assert_eq!(server.name(), "web-1");
    assert!(server.is_locked());
}

#[test]
fn self_shutdown_configured_is_recorded() {
    let mut server = server();
    let at = SelfShutdown::new(3, 30).expect("valid");

    server
        .set_self_shutdown(Some(at))
        .expect("configure self-shutdown");

    assert_eq!(server.self_shutdown(), Some(at));
}

#[test]
fn hostname_change_is_validated_and_stored() {
    let mut server = server();

    server
        .set_hostname("db-1.example.com".to_owned())
        .expect("valid hostname");
    assert_eq!(server.hostname(), Some("db-1.example.com"));

    server
        .set_hostname("db_1.example.com".to_owned())
        .expect("underscore allowed by the spec");
    assert_eq!(server.hostname(), Some("db_1.example.com"));

    let error = server
        .set_hostname("-bad.example.com".to_owned())
        .expect_err("leading hyphen");
    assert!(matches!(error, DomainError::Validation { field, .. } if field == "hostname"));
    assert_eq!(server.hostname(), Some("db_1.example.com"));
}

#[test]
fn root_password_requires_a_running_unlocked_server() {
    let mut server = server();

    let stopped = server
        .change_root_password("hunter2")
        .expect_err("provisioning is not running");
    assert!(matches!(stopped, DomainError::Conflict(_)));

    server.mark_running().expect("running");
    server
        .change_root_password("hunter2")
        .expect("running server accepts a password");

    let blank = server
        .change_root_password(" ")
        .expect_err("blank password");
    assert!(matches!(blank, DomainError::Validation { field, .. } if field == "root_password"));

    server.lock();
    let locked = server
        .change_root_password("hunter2")
        .expect_err("locked server refuses");
    assert!(matches!(locked, DomainError::Conflict(_)));
}

#[test]
fn clone_enters_cloning_and_returns_to_prior_state() {
    let mut server = server();
    server.mark_running().expect("running");
    server.mark_stopped().expect("stopped");

    server.begin_clone().expect("clone begins");
    assert_eq!(server.status(), ServerStatus::Cloning);
    assert_eq!(server.previous_status(), Some(ServerStatus::Stopped));

    server.complete_operation().expect("clone completes");
    assert_eq!(server.status(), ServerStatus::Stopped);
}

#[test]
fn migration_moves_the_server_and_returns_to_prior_state() {
    let mut server = server();
    server.mark_running().expect("running");
    let destination = NodeId::new();

    server.begin_migrate(destination).expect("migrate begins");
    assert_eq!(server.status(), ServerStatus::Migrating);
    assert_eq!(server.pending_node(), Some(destination));

    server.complete_migrate().expect("migrate completes");
    assert_eq!(server.status(), ServerStatus::Running);
    assert_eq!(server.node_id(), destination);
    assert_eq!(server.pending_node(), None);
}

#[test]
fn migration_to_the_same_node_is_rejected() {
    let mut server = server();
    server.mark_running().expect("running");
    let current = server.node_id();

    let error = server
        .begin_migrate(current)
        .expect_err("same node is not a migration");

    assert!(matches!(error, DomainError::Validation { field, .. } if field == "node_id"));
    assert_eq!(server.status(), ServerStatus::Running);
}

#[test]
fn failed_migration_keeps_the_original_node_and_records_the_reason() {
    let mut server = server();
    server.mark_running().expect("running");
    let original = server.node_id();
    server.begin_migrate(NodeId::new()).expect("migrate begins");

    server.fail_migrate("destination unreachable");

    assert_eq!(server.node_id(), original);
    assert_eq!(server.status(), ServerStatus::Error);
    assert_eq!(server.error_reason(), Some("destination unreachable"));
}

#[test]
fn migrating_server_refuses_power_actions() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_migrate(NodeId::new()).expect("migrating");

    let error = server
        .mark_stopped()
        .expect_err("a migrating server cannot stop");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[test]
fn resize_updates_the_spec_and_scales_down_only_when_stopped() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_resize().expect("resizing");

    let smaller = ServerSpec::builder()
        .cores(1)
        .memory_mb(1024)
        .disk_gb(20)
        .image("images:ubuntu/26.04")
        .build()
        .expect("valid");
    let error = server
        .complete_resize(smaller.clone())
        .expect_err("a running server cannot scale down");
    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(server.status(), ServerStatus::Resizing);

    let larger = ServerSpec::builder()
        .cores(4)
        .memory_mb(4096)
        .disk_gb(40)
        .image("images:ubuntu/26.04")
        .build()
        .expect("valid");
    server.complete_resize(larger.clone()).expect("scale up");
    assert_eq!(server.spec(), &larger);
    assert_eq!(server.status(), ServerStatus::Running);
}

#[test]
fn disk_shrink_is_rejected() {
    let mut server = server();
    server.mark_running().expect("running");
    server.mark_stopped().expect("stopped");
    server.begin_resize().expect("resizing");

    let smaller_disk = ServerSpec::builder()
        .cores(2)
        .memory_mb(2048)
        .disk_gb(10)
        .image("images:ubuntu/26.04")
        .build()
        .expect("valid");
    let error = server
        .complete_resize(smaller_disk)
        .expect_err("shrinking a disk is invalid");
    assert!(matches!(error, DomainError::Validation { field, .. } if field == "disk_gb"));
}

#[test]
fn restore_returns_to_running_and_failure_returns_to_prior_state() {
    let mut server = server();
    server.mark_running().expect("running");
    server.begin_restore().expect("restore begins");
    assert_eq!(server.status(), ServerStatus::RestoringBackup);

    server.complete_restore().expect("restore completes");
    assert_eq!(server.status(), ServerStatus::Running);

    server.mark_stopped().expect("stopped");
    server.begin_restore().expect("restore begins");
    server
        .fail_restore("archive corrupt")
        .expect("restore failure recorded");
    assert_eq!(server.status(), ServerStatus::Stopped);
    assert_eq!(server.error_reason(), Some("archive corrupt"));
}

#[test]
fn notes_and_tags_round_trip_and_blank_tags_are_rejected() {
    let mut server = server();
    server.set_notes("owned by support".to_owned());
    server
        .set_tags(["prod".to_owned(), " web ".to_owned()])
        .expect("valid tags");

    assert_eq!(server.notes(), "owned by support");
    assert!(server.has_tag("web"));
    assert_eq!(server.tags().len(), 2);

    assert!(server.add_tag(" ").is_err());
    server.add_tag("db").expect("valid tag");
    assert!(server.remove_tag("db"));
    assert!(!server.remove_tag("db"));
}

#[test]
fn bandwidth_limit_reached_suspends_the_network() {
    let mut server = server();
    server.set_bandwidth_limit(BandwidthLimitGb::from_gb(1).expect("valid"));

    assert!(!server.record_bandwidth(1024));
    assert!(!server.is_bandwidth_suspended());
    assert!(server.record_bandwidth(1024 * 1024 * 1024));
    assert!(server.is_bandwidth_suspended());

    server.unsuspend_bandwidth();
    assert!(!server.is_bandwidth_suspended());
    server.reset_bandwidth_usage();
    assert_eq!(server.bandwidth_usage().used_bytes(), 0);
}

#[test]
fn speed_caps_are_stored() {
    let mut server = server();
    let caps = SpeedCaps::new(
        SpeedCapMbps::from_mbps(100),
        SpeedCapMbps::from_mbps(100),
        SpeedCapMbps::from_mbps(1000),
    )
    .expect("valid caps");

    server.set_speed_caps(caps);

    assert_eq!(server.speed_caps(), caps);
    assert_eq!(server.speed_caps().upload().as_mbps(), 100);
}

#[test]
fn advanced_configuration_changes_are_reported() {
    let mut server = server();

    server
        .advanced_mut()
        .set_boot_order(vec![BootDevice::Disk, BootDevice::CdRom])
        .expect("boot order");
    assert_eq!(
        server.advanced().boot_order(),
        &[BootDevice::Disk, BootDevice::CdRom]
    );

    server.advanced_mut().set_cpu_mode(CpuMode::HostPassthrough);
    assert_eq!(server.advanced().cpu_mode(), &CpuMode::HostPassthrough);

    server
        .advanced_mut()
        .set_cpu_topology(2, 1, 2, 1)
        .expect("matching topology");
    assert_eq!(
        server
            .advanced()
            .cpu_topology()
            .expect("set")
            .cores_per_socket(),
        2
    );

    server
        .advanced_mut()
        .set_cpu_pinning(vec![0, 1], 8)
        .expect("pinning in range");
    server
        .advanced_mut()
        .set_disk_cache(DiskCacheMode::WriteThrough);
    assert_eq!(server.advanced().disk_cache(), DiskCacheMode::WriteThrough);

    server.advanced_mut().set_io_mode(IoMode::Native);
    server
        .advanced_mut()
        .set_iops_limit(Some(1000))
        .expect("positive");
    assert_eq!(server.advanced().iops_limit(), Some(1000));

    let numa = NumaConfig::new(true, Some(0)).expect("numa");
    server.advanced_mut().set_numa(numa);
    assert!(server.advanced().numa().enabled());

    server
        .advanced_mut()
        .set_memory_overcommit(OvercommitRatio::from_percent(150).expect("valid"));
    assert_eq!(server.advanced().memory_overcommit().percent(), 150);
}

#[test]
fn advanced_configuration_rejects_invalid_values() {
    let mut server = server();

    assert!(server.advanced_mut().set_cpu_topology(2, 2, 2, 1).is_err());
    assert!(server.advanced_mut().set_cpu_pinning(vec![0], 0).is_err());
    assert!(server.advanced_mut().set_iops_limit(Some(0)).is_err());
    assert!(OvercommitRatio::from_percent(50).is_err());
}

#[test]
fn iso_attach_goes_through_the_cdrom_slot() {
    let mut server = server();
    let first = Uuid::now_v7();
    let second = Uuid::now_v7();

    server
        .advanced_mut()
        .attach_cdrom(CdRomSlot::Primary, first)
        .expect("first iso");
    assert_eq!(server.advanced().cdrom(CdRomSlot::Primary), Some(first));

    let error = server
        .advanced_mut()
        .attach_cdrom(CdRomSlot::Primary, second)
        .expect_err("slot occupied");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[test]
fn plan_upgrade_references_the_new_plan() {
    let mut server = server();
    server.mark_running().expect("running");
    let plan = Uuid::now_v7();
    let larger = ServerSpec::builder()
        .cores(4)
        .memory_mb(4096)
        .disk_gb(40)
        .image("images:ubuntu/26.04")
        .build()
        .expect("valid");

    server.upgrade_plan(plan, larger.clone()).expect("upgrade");

    assert_eq!(server.plan_id(), Some(plan));
    assert_eq!(server.spec(), &larger);
}

#[test]
fn plan_downgrade_below_usage_is_refused_while_running() {
    let mut server = server();
    server.mark_running().expect("running");
    let smaller = ServerSpec::builder()
        .cores(2)
        .memory_mb(2048)
        .disk_gb(10)
        .image("images:ubuntu/26.04")
        .build()
        .expect("valid");

    let error = server
        .upgrade_plan(Uuid::now_v7(), smaller)
        .expect_err("downgrade on a running server");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[test]
fn suspend_marks_the_server_and_deleting_cannot_be_suspended() {
    let mut instance = server();
    instance.suspend().expect("suspend");
    assert!(instance.is_suspended());
    instance.unsuspend();
    assert!(!instance.is_suspended());

    let mut deleting = server();
    deleting.mark_deleting().expect("deleting");
    assert!(matches!(deleting.suspend(), Err(DomainError::Conflict(_))));
}

#[test]
fn suspension_transitions_the_status_to_suspended_and_back_to_stopped() {
    let mut server = server();
    server.mark_running().expect("running");
    server.suspend().expect("suspended");
    assert_eq!(server.status().as_str(), "suspended");
    assert!(server.is_suspended());

    server.unsuspend();
    assert_eq!(server.status(), ServerStatus::Stopped);
    assert!(!server.is_suspended());
}

#[test]
fn a_suspended_server_finishes_reinstalling_still_suspended() {
    let mut server = server();
    server.mark_running().expect("running");
    server.suspend().expect("suspended");
    server.start_install().expect("reinstalling");

    server.finish_install().expect("finished");

    assert_eq!(server.status().as_str(), "suspended");
    assert!(server.is_suspended());
}

#[test]
fn restore_state_validates_operation_invariants() {
    let mut server = server();
    let node = server.node_id();
    let missing_reason = server
        .restore_state(ServerStatus::Error, None, None, None)
        .expect_err("error needs a reason");
    assert!(
        matches!(missing_reason, DomainError::Validation { field, .. } if field == "error_reason")
    );

    let missing_previous = server
        .restore_state(ServerStatus::Rebuilding, None, None, None)
        .expect_err("operation needs a prior state");
    assert!(
        matches!(missing_previous, DomainError::Validation { field, .. } if field == "previous_status")
    );

    let same_node = server
        .restore_state(
            ServerStatus::Migrating,
            None,
            Some(ServerStatus::Running),
            Some(node),
        )
        .expect_err("migration needs a distinct destination");
    assert!(matches!(same_node, DomainError::Validation { field, .. } if field == "pending_node"));

    let destination = NodeId::new();
    server
        .restore_state(
            ServerStatus::Migrating,
            None,
            Some(ServerStatus::Stopped),
            Some(destination),
        )
        .expect("valid stored migration");
    assert_eq!(server.status(), ServerStatus::Migrating);
    assert_eq!(server.previous_status(), Some(ServerStatus::Stopped));
    assert_eq!(server.pending_node(), Some(destination));
}

#[test]
fn restore_rescue_requires_a_password() {
    let mut server = server();
    assert!(server.restore_rescue(true, None).is_err());
    server
        .restore_rescue(true, Some("secret".to_owned()))
        .expect("valid rescue state");
    assert!(server.rescue_enabled());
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

#[test]
fn reinstall_preserves_suspension_and_records_failure_reason() {
    let mut server = server();
    server.mark_running().expect("running");
    server.suspend().expect("suspended");
    server.start_install().expect("installing");

    assert_eq!(server.status(), ServerStatus::Installing);
    assert!(server.is_conflict());

    server.finish_install().expect("finish");
    assert_eq!(server.status(), ServerStatus::Suspended);
    assert!(server.is_suspended());

    server.start_install().expect("reinstalling");
    server.fail_install("script exited 1").expect("failed");
    assert_eq!(server.status(), ServerStatus::ReinstallFailed);
    assert_eq!(server.error_reason(), Some("script exited 1"));
}

#[test]
fn initial_install_failure_lands_in_install_failed() {
    let mut server = server();
    server.start_install().expect("installing");
    server.fail_install("missing runtime").expect("failed");

    assert_eq!(server.status(), ServerStatus::InstallFailed);
    assert_eq!(server.error_reason(), Some("missing runtime"));
}

#[test]
fn short_ids_do_not_repeat_the_uuid_timestamp() {
    // Two UUIDv7 values minted in the same millisecond share their leading
    // timestamp bits, so the short id must come from the random part.
    let first = ServerId::from_uuid(
        Uuid::parse_str("01900000-0000-7000-8000-000000000001").expect("a uuid"),
    );
    let second = ServerId::from_uuid(
        Uuid::parse_str("01900000-0000-7000-8000-000000000002").expect("a uuid"),
    );
    let first_short = short_id_for(first);
    let second_short = short_id_for(second);

    assert_eq!(first_short.len(), 8);
    assert_eq!(second_short.len(), 8);
    assert_ne!(first_short, second_short);
}
