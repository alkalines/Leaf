//! Incus executor behavior: typed pool and instance operations, confinement,
//! error mapping, and requirements.

use std::path::PathBuf;

use crate::common::{ErrorSpec, FakeIncus, Layout, Recorded, canonical, executor};
use incus_executor::{
    Access, ExecutorError, ExecutorSettings, INCUS_STATE_DIR, InstanceCreateRequest, InstanceKind,
    InstanceLifecycle, InstanceStatus, InstanceSummary, NetworkMode, PoolRequest, PoolSummary,
    REQUIREMENTS,
};
use provider_incus::{IncusCreateRequest, IncusStatus};
use serde_json::json;

#[tokio::test]
async fn create_pool_sends_the_expected_daemon_request() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let executor = executor(&fake, layout.settings());
    let source_dir = layout.root.join("leaf-data");
    std::fs::create_dir_all(&source_dir).expect("pool source");
    let expected_source = canonical(&source_dir);

    let pool = executor
        .create_pool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: source_dir.display().to_string(),
        })
        .await
        .expect("pool created");

    assert_eq!(
        pool,
        PoolSummary {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: Some(expected_source.clone()),
        }
    );
    assert_eq!(
        fake.calls(),
        vec![Recorded::Request {
            method: "POST".to_owned(),
            path: "/storage-pools".to_owned(),
            body: Some(json!({
                "name": "leaf-data",
                "driver": "dir",
                "config": { "source": expected_source },
            })),
        }]
    );
}

#[tokio::test]
async fn pool_bound_directly_to_an_allowed_data_root_is_forwarded() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let executor = executor(&fake, layout.settings());
    let expected_source = canonical(&layout.root);

    let pool = executor
        .create_pool(PoolRequest {
            name: "leaf".to_owned(),
            driver: "dir".to_owned(),
            source: layout.root.display().to_string(),
        })
        .await
        .expect("pool bound to the data root itself");

    assert_eq!(pool.source, Some(expected_source.clone()));
    assert_eq!(
        fake.calls(),
        vec![Recorded::Request {
            method: "POST".to_owned(),
            path: "/storage-pools".to_owned(),
            body: Some(json!({
                "name": "leaf",
                "driver": "dir",
                "config": { "source": expected_source },
            })),
        }]
    );

    let sibling = layout.root.parent().expect("tempdir").join("sibling");
    std::fs::create_dir_all(&sibling).expect("sibling dir");
    let error = executor
        .create_pool(PoolRequest {
            name: "leaf-sibling".to_owned(),
            driver: "dir".to_owned(),
            source: sibling.display().to_string(),
        })
        .await
        .expect_err("source outside the allowed data root is refused");
    assert!(
        matches!(error, ExecutorError::Forbidden { ref field, .. } if field == "source"),
        "{error:?}"
    );
    assert_eq!(
        fake.calls().len(),
        1,
        "the refused source never reaches incus"
    );
}

#[tokio::test]
async fn delete_pool_sends_a_delete_and_list_pools_reads_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_pools(vec![json!({
        "name": "leaf-data",
        "driver": "dir",
        "config": { "source": "/data/leaf-data" },
    })]);
    let executor = executor(&fake, layout.settings());

    executor.delete_pool("leaf-data").await.expect("deleted");
    let pools = executor.list_pools().await.expect("listed");

    assert_eq!(
        pools,
        vec![PoolSummary {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: Some("/data/leaf-data".to_owned()),
        }]
    );
    assert_eq!(
        fake.calls(),
        vec![
            Recorded::Request {
                method: "DELETE".to_owned(),
                path: "/storage-pools/leaf-data".to_owned(),
                body: None,
            },
            Recorded::Request {
                method: "GET".to_owned(),
                path: "/storage-pools?recursion=1".to_owned(),
                body: None,
            },
        ]
    );
}

#[tokio::test]
async fn invalid_pool_requests_are_refused_without_touching_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let executor = executor(&fake, layout.settings());
    let valid_source = layout.source("pool");
    let long_name = "a".repeat(65);

    for name in [
        "",
        "Leaf",
        "has space",
        "bad/name",
        "-leading",
        long_name.as_str(),
    ] {
        let error = executor
            .create_pool(PoolRequest {
                name: name.to_owned(),
                driver: "dir".to_owned(),
                source: valid_source.clone(),
            })
            .await
            .expect_err("invalid pool name");
        match error {
            ExecutorError::Validation { field, .. } => assert_eq!(field, "name", "name {name:?}"),
            other => panic!("expected validation error for {name:?}, got {other:?}"),
        }
    }

    let error = executor
        .create_pool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "zfs".to_owned(),
            source: valid_source.clone(),
        })
        .await
        .expect_err("disallowed driver");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "driver"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let error = executor
        .create_pool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: "relative/pool".to_owned(),
        })
        .await
        .expect_err("relative source");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "source"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let outside = layout.root.parent().expect("tempdir").join("outside");
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::os::unix::fs::symlink(&outside, layout.root.join("escape")).expect("symlink");

    for source in [
        "/etc/leaf-pool".to_owned(),
        layout.root.join("..").join("outside").display().to_string(),
        format!("{INCUS_STATE_DIR}/storage"),
        layout.root.join("escape").display().to_string(),
    ] {
        let error = executor
            .create_pool(PoolRequest {
                name: "leaf-data".to_owned(),
                driver: "dir".to_owned(),
                source: source.clone(),
            })
            .await
            .expect_err("escaped source");
        match error {
            ExecutorError::Forbidden { field, .. } => {
                assert_eq!(field, "source", "source {source:?}");
            }
            other => panic!("expected forbidden error for {source:?}, got {other:?}"),
        }
    }

    let error = executor
        .delete_pool("Bad Name")
        .await
        .expect_err("invalid delete name");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "name"),
        other => panic!("expected validation error, got {other:?}"),
    }

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn instance_operations_delegate_to_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_instances(vec![
        json!({ "name": "leaf-a", "status": "Running" }),
        json!({ "name": "leaf-b", "status": "Stopped" }),
    ]);
    fake.set_instance_status(IncusStatus::Running);
    fake.set_pool_source("leaf", &layout.source("pool"));
    let executor = executor(&fake, layout.settings());

    let instances = executor.list_instances().await.expect("listed");
    assert_eq!(
        instances,
        vec![
            InstanceSummary {
                name: "leaf-a".to_owned(),
                status: InstanceLifecycle::Running,
            },
            InstanceSummary {
                name: "leaf-b".to_owned(),
                status: InstanceLifecycle::Stopped,
            },
        ]
    );

    let status = executor.instance_status("leaf-a").await.expect("status");
    assert_eq!(
        status,
        InstanceStatus {
            name: "leaf-a".to_owned(),
            status: InstanceLifecycle::Running,
            memory_limit_mb: 512,
        }
    );

    executor
        .create_instance(InstanceCreateRequest {
            name: "leaf-a".to_owned(),
            kind: InstanceKind::Vm,
            image: "images:ubuntu/24.04".to_owned(),
            cores: 2,
            memory_mb: 1024,
            disk_gb: 10,
            network: Some("leaf-net".to_owned()),
            pool: None,
        })
        .await
        .expect("created");

    executor.start_instance("leaf-a").await.expect("started");
    executor.stop_instance("leaf-a").await.expect("stopped");
    executor
        .force_stop_instance("leaf-a")
        .await
        .expect("force stopped");
    executor.delete_instance("leaf-a").await.expect("deleted");

    assert_eq!(
        fake.calls(),
        vec![
            Recorded::Request {
                method: "GET".to_owned(),
                path: "/instances?recursion=1".to_owned(),
                body: None,
            },
            Recorded::Get("leaf-a".to_owned()),
            Recorded::Request {
                method: "GET".to_owned(),
                path: "/storage-pools/leaf".to_owned(),
                body: None,
            },
            Recorded::Create(IncusCreateRequest {
                name: "leaf-a".to_owned(),
                kind: "virtual-machine".to_owned(),
                image: "images:ubuntu/24.04".to_owned(),
                cores: 2,
                memory_mb: 1024,
                disk_gb: 10,
                network: Some("leaf-net".to_owned()),
                pool: Some("leaf".to_owned()),
            }),
            Recorded::Wait("op-create".to_owned()),
            Recorded::SetState {
                name: "leaf-a".to_owned(),
                action: "start".to_owned(),
            },
            Recorded::Wait("op-start".to_owned()),
            Recorded::SetState {
                name: "leaf-a".to_owned(),
                action: "stop".to_owned(),
            },
            Recorded::Wait("op-stop".to_owned()),
            Recorded::Request {
                method: "PUT".to_owned(),
                path: "/instances/leaf-a/state".to_owned(),
                body: Some(json!({ "action": "stop", "force": true })),
            },
            Recorded::Delete("leaf-a".to_owned()),
            Recorded::Wait("op-delete".to_owned()),
        ]
    );
}

#[tokio::test]
async fn create_instance_uses_a_named_pool_confined_to_allowed_roots() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_pool_source("leaf-extra", &layout.source("extra"));
    let executor = executor(&fake, layout.settings());

    executor
        .create_instance(InstanceCreateRequest {
            name: "leaf-container".to_owned(),
            kind: InstanceKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 256,
            disk_gb: 2,
            network: None,
            pool: Some("leaf-extra".to_owned()),
        })
        .await
        .expect("created");

    assert_eq!(
        fake.calls(),
        vec![
            Recorded::Request {
                method: "GET".to_owned(),
                path: "/storage-pools/leaf-extra".to_owned(),
                body: None,
            },
            Recorded::Create(IncusCreateRequest {
                name: "leaf-container".to_owned(),
                kind: "container".to_owned(),
                image: "images:alpine/3.22".to_owned(),
                cores: 1,
                memory_mb: 256,
                disk_gb: 2,
                network: None,
                pool: Some("leaf-extra".to_owned()),
            }),
            Recorded::Wait("op-create".to_owned()),
        ]
    );

    let escaped = FakeIncus::default();
    escaped.set_pool_source("leaf", "/etc/incus-pool");
    let escaped_executor = crate::common::executor(&escaped, layout.settings());
    let error = escaped_executor
        .create_instance(InstanceCreateRequest {
            name: "leaf-container".to_owned(),
            kind: InstanceKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 256,
            disk_gb: 2,
            network: None,
            pool: None,
        })
        .await
        .expect_err("pool outside allowed roots");
    match error {
        ExecutorError::Forbidden { field, .. } => assert_eq!(field, "pool"),
        other => panic!("expected forbidden error, got {other:?}"),
    }
    assert_eq!(
        escaped.calls(),
        vec![Recorded::Request {
            method: "GET".to_owned(),
            path: "/storage-pools/leaf".to_owned(),
            body: None,
        }]
    );
}

#[tokio::test]
async fn invalid_instance_requests_are_refused_without_touching_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let executor = executor(&fake, layout.settings());
    let long_name = "a".repeat(65);

    for name in [
        "",
        "has space",
        "bad/name",
        "bad\\name",
        "-leading",
        "a..b",
        long_name.as_str(),
    ] {
        let error = executor
            .instance_status(name)
            .await
            .expect_err("invalid instance name");
        match error {
            ExecutorError::Validation { field, .. } => {
                assert_eq!(field, "name", "name {name:?}");
            }
            other => panic!("expected validation error for {name:?}, got {other:?}"),
        }
    }

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn invalid_instance_create_requests_are_refused_without_touching_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let executor = executor(&fake, layout.settings());

    let base = InstanceCreateRequest {
        name: "leaf-a".to_owned(),
        kind: InstanceKind::Container,
        image: "images:alpine/3.22".to_owned(),
        cores: 1,
        memory_mb: 256,
        disk_gb: 2,
        network: None,
        pool: None,
    };

    let mut bad_image = base.clone();
    bad_image.image = "images with space".to_owned();
    let error = executor
        .create_instance(bad_image)
        .await
        .expect_err("invalid image");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "image"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let mut bad_network = base.clone();
    bad_network.network = Some("bad network".to_owned());
    let error = executor
        .create_instance(bad_network)
        .await
        .expect_err("invalid network");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "network"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let mut bad_pool = base.clone();
    bad_pool.pool = Some("Bad".to_owned());
    let error = executor
        .create_instance(bad_pool)
        .await
        .expect_err("invalid pool");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "pool"),
        other => panic!("expected validation error, got {other:?}"),
    }

    for (request, field) in [
        (
            {
                let mut request = base.clone();
                request.cores = 0;
                request
            },
            "cores",
        ),
        (
            {
                let mut request = base.clone();
                request.memory_mb = 0;
                request
            },
            "memory_mb",
        ),
        (
            {
                let mut request = base.clone();
                request.disk_gb = 0;
                request
            },
            "disk_gb",
        ),
    ] {
        let error = executor
            .create_instance(request)
            .await
            .expect_err("invalid limits");
        match error {
            ExecutorError::Validation {
                field: reported, ..
            } => assert_eq!(reported, field),
            other => panic!("expected validation error for {field}, got {other:?}"),
        }
    }

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn incus_errors_map_to_structured_reasons() {
    let layout = Layout::new();
    let settings = layout.settings();

    let fake = FakeIncus::default();
    fake.fail_get(ErrorSpec::transport("socket unreachable"));
    let executor = super::common::executor(&fake, settings.clone());
    assert!(matches!(
        executor
            .instance_status("leaf-a")
            .await
            .expect_err("unreachable"),
        ExecutorError::Unavailable { .. }
    ));

    let fake = FakeIncus::default();
    fake.fail_get(ErrorSpec::refused(404, "not found"));
    let executor = super::common::executor(&fake, settings.clone());
    assert!(matches!(
        executor
            .instance_status("leaf-a")
            .await
            .expect_err("missing"),
        ExecutorError::NotFound { .. }
    ));

    let fake = FakeIncus::default();
    fake.fail_set_state(ErrorSpec::refused(409, "already running"));
    let executor = super::common::executor(&fake, settings.clone());
    assert!(matches!(
        executor
            .start_instance("leaf-a")
            .await
            .expect_err("conflict"),
        ExecutorError::Conflict { .. }
    ));

    let fake = FakeIncus::default();
    fake.fail_delete(ErrorSpec::refused(500, "daemon error"));
    let executor = super::common::executor(&fake, settings.clone());
    assert!(matches!(
        executor
            .delete_instance("leaf-a")
            .await
            .expect_err("unavailable"),
        ExecutorError::Unavailable { .. }
    ));

    let fake = FakeIncus::default();
    fake.fail_request(ErrorSpec::refused(404, "no such pool"));
    let executor = super::common::executor(&fake, settings.clone());
    assert!(matches!(
        executor
            .delete_pool("leaf-data")
            .await
            .expect_err("missing"),
        ExecutorError::NotFound { .. }
    ));

    let fake = FakeIncus::default();
    fake.fail_request(ErrorSpec::refused(400, "bad request"));
    let executor = super::common::executor(&fake, settings);
    assert!(matches!(
        executor.list_pools().await.expect_err("rejected"),
        ExecutorError::Rejected { .. }
    ));
}

#[tokio::test]
async fn create_instance_maps_a_conflict_from_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_pool_source("leaf", &layout.source("pool"));
    fake.fail_create(ErrorSpec::refused(409, "instance exists"));
    let executor = executor(&fake, layout.settings());

    let error = executor
        .create_instance(InstanceCreateRequest {
            name: "leaf-a".to_owned(),
            kind: InstanceKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 256,
            disk_gb: 2,
            network: None,
            pool: None,
        })
        .await
        .expect_err("conflict");
    assert!(matches!(error, ExecutorError::Conflict { .. }));
}

#[tokio::test]
async fn a_failed_operation_wait_maps_to_unavailable() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_pool_source("leaf", &layout.source("pool"));
    fake.fail_wait(ErrorSpec::transport("operation stream closed"));
    let executor = executor(&fake, layout.settings());

    let error = executor
        .create_instance(InstanceCreateRequest {
            name: "leaf-a".to_owned(),
            kind: InstanceKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 256,
            disk_gb: 2,
            network: None,
            pool: None,
        })
        .await
        .expect_err("wait failure");
    assert!(matches!(error, ExecutorError::Unavailable { .. }));
}

#[test]
fn settings_reject_state_and_roots_inside_the_incus_state_directory() {
    let layout = Layout::new();
    let socket = layout.socket_path.clone();

    let error = ExecutorSettings::new(socket.clone(), layout.state_dir.clone(), Vec::new())
        .expect_err("empty roots");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "allowed_roots"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let error = ExecutorSettings::new(
        PathBuf::from("incus.sock"),
        layout.state_dir.clone(),
        vec![layout.root.clone()],
    )
    .expect_err("relative socket");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "socket_path"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let error = ExecutorSettings::new(
        socket.clone(),
        layout.state_dir.clone(),
        vec![PathBuf::from("data")],
    )
    .expect_err("relative root");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "allowed_roots"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let error = ExecutorSettings::new(
        socket.clone(),
        PathBuf::from(format!("{INCUS_STATE_DIR}/leaf-state")),
        vec![layout.root.clone()],
    )
    .expect_err("state inside incus");
    match error {
        ExecutorError::Forbidden { field, .. } => assert_eq!(field, "state_dir"),
        other => panic!("expected forbidden error, got {other:?}"),
    }

    let error = ExecutorSettings::new(
        socket,
        layout.state_dir.clone(),
        vec![PathBuf::from(format!("{INCUS_STATE_DIR}/storage"))],
    )
    .expect_err("root inside incus");
    match error {
        ExecutorError::Forbidden { field, .. } => assert_eq!(field, "allowed_roots"),
        other => panic!("expected forbidden error, got {other:?}"),
    }
}

#[test]
fn settings_expose_the_socket_state_dir_and_allowed_roots() {
    let layout = Layout::new();
    let settings = layout.settings();
    let expected_root = PathBuf::from(canonical(&layout.root));
    let expected_state = PathBuf::from(canonical(&layout.state_dir));

    assert_eq!(settings.socket_path(), layout.socket_path.as_path());
    assert_eq!(settings.state_dir(), expected_state.as_path());
    assert_eq!(
        settings.allowed_roots(),
        std::slice::from_ref(&expected_root)
    );

    let fake = FakeIncus::default();
    let executor = executor(&fake, settings.clone());
    assert_eq!(executor.settings(), &settings);
    assert_eq!(executor.allowed_roots(), &[expected_root]);
    assert_eq!(executor.socket_path(), layout.socket_path.as_path());
    assert_eq!(executor.state_dir(), expected_state.as_path());
}

#[test]
fn state_paths_are_confined_to_the_state_directory() {
    let layout = Layout::new();
    let settings = layout.settings();
    let expected_state = PathBuf::from(canonical(&layout.state_dir));

    let path = settings
        .state_path("instances/leaf-a.json")
        .expect("confined state path");
    assert_eq!(path, expected_state.join("instances/leaf-a.json"));

    for relative in ["../escape", "instances/../../escape", "instances/../escape"] {
        let error = settings
            .state_path(relative)
            .expect_err("traversal refused");
        match error {
            ExecutorError::Forbidden { field, .. } => assert_eq!(field, "path"),
            other => panic!("expected forbidden error, got {other:?}"),
        }
    }

    for relative in ["", "/etc/passwd"] {
        let error = settings.state_path(relative).expect_err("unconfined path");
        match error {
            ExecutorError::Validation { field, .. } => assert_eq!(field, "path"),
            other => panic!("expected validation error, got {other:?}"),
        }
    }

    let outside = layout.root.parent().expect("tempdir").join("outside-state");
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::os::unix::fs::symlink(&outside, layout.state_dir.join("escape")).expect("symlink");

    let error = settings
        .state_path("escape/file.json")
        .expect_err("symlink escape refused");
    match error {
        ExecutorError::Forbidden { field, .. } => assert_eq!(field, "path"),
        other => panic!("expected forbidden error, got {other:?}"),
    }
}

#[test]
fn requirements_declare_the_incus_socket_only_with_no_network_or_capabilities() {
    assert_eq!(REQUIREMENTS.access, Access::IncusSocketOnly);
    assert_eq!(REQUIREMENTS.network, NetworkMode::None);
    assert_eq!(REQUIREMENTS.capabilities, []);
}
