//! Docker policy broker tests: allowed operations and policy refusals.

use std::path::PathBuf;

use docker_policy_broker::{
    Access, BrokerError, BrokerPolicy, Capability, DockerRequest, DockerResponse, IpcTransport,
    NetworkMode, REQUIREMENTS, User,
};
use serde_json::{Value, json};

use crate::common::{FakeDocker, Layout, allowed_create, create_request};

async fn create(layout: &Layout, fake: &FakeDocker, body: Value) -> Result<(), BrokerError> {
    let broker = Layout::broker(fake, layout.policy());
    broker.handle(create_request(body)).await.map(|_| ())
}

#[tokio::test]
async fn transport_response_and_failure_are_propagated() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    fake.set_response(DockerResponse {
        status: 201,
        body: json!({ "Id": "custom-id" }),
    });
    let broker = Layout::broker(&fake, layout.policy());
    let response = broker
        .handle(create_request(allowed_create(&layout)))
        .await
        .expect("create");
    assert_eq!(response.status, 201);
    assert_eq!(response.body["Id"], "custom-id");

    fake.set_error(BrokerError::Unavailable {
        reason: "docker down".to_owned(),
    });
    let error = broker
        .handle(DockerRequest {
            method: "GET".to_owned(),
            path: "/_ping".to_owned(),
            body: None,
        })
        .await
        .expect_err("unavailable");
    assert_eq!(
        error,
        BrokerError::Unavailable {
            reason: "docker down".to_owned()
        }
    );
}

fn refused_field(error: BrokerError) -> String {
    match error {
        BrokerError::Refused { field, .. } => field,
        other => panic!("expected refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn allowed_container_create_is_validated_and_forwarded() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let broker = Layout::broker(&fake, layout.policy());

    let response = broker
        .handle(create_request(allowed_create(&layout)))
        .await
        .expect("allowed create");

    assert_eq!(response.status, 200);
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[0].path, "/containers/create?name=leaf-test");
    let forwarded = calls[0].body.as_ref().expect("body forwarded");
    assert_eq!(forwarded["Image"], "pelican/rust:1");
    assert_eq!(forwarded["HostConfig"]["NetworkMode"], "leaf-abc");
}

#[tokio::test]
async fn container_lifecycle_and_streaming_endpoints_are_forwarded() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let broker = Layout::broker(&fake, layout.policy());

    let requests = vec![
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc123/start".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc123/stop?t=10".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc123/restart".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc123/kill?signal=SIGKILL".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "DELETE".to_owned(),
            path: "/containers/abc123?force=1&v=1".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/abc123/json".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/abc123/logs?follow=0&stdout=1&stderr=1&tail=100".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc123/attach?stream=1&stdout=1&stderr=1".to_owned(),
            body: None,
        },
    ];
    for request in requests {
        broker.handle(request).await.expect("allowed request");
    }
    assert_eq!(fake.calls().len(), 8);
}

#[tokio::test]
async fn image_allowlist_matches_patterns_and_refuses_others() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    for image in ["ghcr.io/pelican-eggs/java_21", "pelican/rust:1"] {
        let mut body = allowed_create(&layout);
        body["Image"] = json!(image);
        create(&layout, &fake, body).await.expect("allowed image");
    }
    for image in [
        "docker.io/library/ubuntu:24.04",
        "",
        "pelican/",
        "~pelican/rust",
    ] {
        let mut body = allowed_create(&layout);
        body["Image"] = json!(image);
        let error = create(&layout, &fake, body)
            .await
            .expect_err("refused image");
        assert_eq!(refused_field(error), "Image");
    }
    assert_eq_calls(&fake, 2);
}

fn assert_eq_calls(fake: &FakeDocker, expected: usize) {
    assert_eq!(fake.calls().len(), expected);
}

#[tokio::test]
async fn bind_and_mount_sources_are_confined_to_allowed_roots() {
    let layout = Layout::new();
    let fake = FakeDocker::new();

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Binds"] = json!([format!(
        "{}:/mnt/server:ro",
        layout.root.join("server-2").display()
    )]);
    body["HostConfig"]
        .as_object_mut()
        .expect("object")
        .remove("Mounts");
    create(&layout, &fake, body).await.expect("allowed bind");

    let outside = layout.outside.join("secret");
    for source in [
        outside.to_string_lossy().into_owned(),
        "relative/path".to_owned(),
    ] {
        let mut body = allowed_create(&layout);
        body["HostConfig"]["Binds"] = json!([format!("{source}:/mnt/server")]);
        body["HostConfig"]
            .as_object_mut()
            .expect("object")
            .remove("Mounts");
        let error = create(&layout, &fake, body)
            .await
            .expect_err("refused bind");
        assert_eq!(refused_field(error), "Binds");
    }

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Mounts"] = json!([{
        "Type": "bind",
        "Source": outside.to_string_lossy(),
        "Target": "/mnt/server"
    }]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused mount");
    assert_eq!(refused_field(error), "Mounts");
    assert_eq!(fake.calls().len(), 1);
}

#[tokio::test]
async fn symlink_escapes_out_of_allowed_roots_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let link = layout.root.join("escape");
    std::os::unix::fs::symlink(&layout.outside, &link).expect("symlink");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Mounts"] = json!([{
        "Type": "bind",
        "Source": link.to_string_lossy(),
        "Target": "/mnt/server"
    }]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused escape");
    assert_eq!(refused_field(error), "Mounts");
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn sensitive_mount_targets_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    for target in [
        "/",
        "/etc",
        "/etc/leaf",
        "/proc",
        "/sys",
        "/var/lib/incus",
        "/var/run/docker.sock",
        "/run/docker.sock",
        "/var/lib/docker",
    ] {
        let mut body = allowed_create(&layout);
        body["HostConfig"]["Mounts"] = json!([{
            "Type": "bind",
            "Source": layout.root.join("server-1").to_string_lossy(),
            "Target": target
        }]);
        let error = create(&layout, &fake, body)
            .await
            .expect_err("refused target");
        assert_eq!(refused_field(error), "Mounts", "target {target}");
    }
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn bind_propagation_and_unknown_mount_types_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();

    let mut body = allowed_create(&layout);
    body["HostConfig"]
        .as_object_mut()
        .expect("object")
        .remove("Mounts");
    body["HostConfig"]["Binds"] = json!([format!(
        "{}:/mnt/server:rshared",
        layout.root.join("server-1").display()
    )]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused propagation");
    assert_eq!(refused_field(error), "Binds");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Mounts"] = json!([{
        "Type": "volume",
        "Source": "named-volume",
        "Target": "/mnt/server"
    }]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused volume");
    assert_eq!(refused_field(error), "Mounts");
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn devices_require_an_explicit_allowlist() {
    let layout = Layout::new();
    let fake = FakeDocker::new();

    let device = json!([{
        "PathOnHost": "/dev/dri/renderD128",
        "PathInContainer": "/dev/dri/renderD128",
        "CgroupPermissions": "rwm"
    }]);

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Devices"] = device.clone();
    let error = create(&layout, &fake, body)
        .await
        .expect_err("empty allowlist refuses");
    assert_eq!(refused_field(error), "Devices");

    let policy = layout.policy_with(vec!["/dev/dri/*".to_owned()], Vec::new());
    let broker = Layout::broker(&fake, policy);
    let mut body = allowed_create(&layout);
    body["HostConfig"]["Devices"] = device;
    broker
        .handle(create_request(body))
        .await
        .expect("allowlisted device");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Devices"] = json!([{
        "PathOnHost": "/dev/sda",
        "PathInContainer": "/dev/sda",
        "CgroupPermissions": "rwm"
    }]);
    let error = broker
        .handle(create_request(body))
        .await
        .expect_err("unlisted device");
    assert_eq!(refused_field(error), "Devices");
    assert_eq!(fake.calls().len(), 1);
}

#[tokio::test]
async fn networks_must_match_the_allowlist_and_never_host() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    for network in ["leaf-abc", "ip-10-0-0-1", "leaf-install"] {
        let mut body = allowed_create(&layout);
        body["HostConfig"]["NetworkMode"] = json!(network);
        create(&layout, &fake, body).await.expect("allowed network");
    }
    for network in ["host", "bridge", "default", "other-net", ""] {
        let mut body = allowed_create(&layout);
        body["HostConfig"]["NetworkMode"] = json!(network);
        let error = create(&layout, &fake, body)
            .await
            .expect_err("refused network");
        assert_eq!(refused_field(error), "NetworkMode", "network {network}");
    }

    let mut body = allowed_create(&layout);
    body["HostConfig"]
        .as_object_mut()
        .expect("object")
        .remove("NetworkMode");
    let error = create(&layout, &fake, body)
        .await
        .expect_err("missing network");
    assert_eq!(refused_field(error), "NetworkMode");

    let mut body = allowed_create(&layout);
    body["NetworkingConfig"] = json!({
        "EndpointsConfig": {
            "other-net": {}
        }
    });
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused endpoint network");
    assert_eq!(refused_field(error), "NetworkingConfig");
    assert_eq!(fake.calls().len(), 3);
}

#[tokio::test]
async fn capabilities_require_an_allowlist_and_refuse_privileged() {
    let layout = Layout::new();
    let fake = FakeDocker::new();

    let mut body = allowed_create(&layout);
    body["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE"]);
    create(&layout, &fake, body)
        .await
        .expect("allowed capability");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["CapAdd"] = json!(["SYS_ADMIN"]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused capability");
    assert_eq!(refused_field(error), "CapAdd");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["CapDrop"] = json!(["SYS_ADMIN"]);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused drop");
    assert_eq!(refused_field(error), "CapDrop");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Privileged"] = json!(true);
    let error = create(&layout, &fake, body)
        .await
        .expect_err("refused privileged");
    assert_eq!(refused_field(error), "Privileged");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Privileged"] = json!(false);
    create(&layout, &fake, body).await.expect("non-privileged");

    let policy = layout.policy_with(Vec::new(), Vec::new());
    let broker = Layout::broker(&fake, policy);
    let mut body = allowed_create(&layout);
    body["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE"]);
    let error = broker
        .handle(create_request(body))
        .await
        .expect_err("empty capability allowlist");
    assert_eq!(refused_field(error), "CapAdd");
    assert_eq!(fake.calls().len(), 2);
}

#[tokio::test]
async fn host_and_shared_namespaces_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    for field in [
        "PidMode",
        "IpcMode",
        "UTSMode",
        "UsernsMode",
        "CgroupnsMode",
    ] {
        for mode in ["host", "container:other"] {
            let mut body = allowed_create(&layout);
            body["HostConfig"][field] = json!(mode);
            let error = create(&layout, &fake, body)
                .await
                .expect_err("refused namespace");
            assert_eq!(refused_field(error), field, "field {field} mode {mode}");
        }
    }
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn unknown_host_access_fields_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let smuggle = [
        (
            "HostConfig",
            json!({ "ExtraHosts": ["host.docker.internal:host-gateway"] }),
        ),
        ("HostConfig", json!({ "VolumesFrom": ["other"] })),
        (
            "HostConfig",
            json!({ "DeviceRequests": [{"Driver": "nvidia"}] }),
        ),
        (
            "HostConfig",
            json!({ "SecurityOpt": ["seccomp=unconfined"] }),
        ),
        ("HostConfig", json!({ "Runtime": "runsc" })),
    ];
    for (section, patch) in smuggle {
        let mut body = allowed_create(&layout);
        for (key, value) in patch.as_object().expect("object") {
            body[section][key] = value.clone();
        }
        let error = create(&layout, &fake, body)
            .await
            .expect_err("refused field");
        assert!(matches!(error, BrokerError::Refused { .. }), "{error:?}");
    }
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn malformed_requests_and_unknown_endpoints_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let broker = Layout::broker(&fake, layout.policy());

    let requests = [
        DockerRequest {
            method: "PUT".to_owned(),
            path: "/containers/abc/start".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/../etc/passwd".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/%2e%2e/json".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/abc/export".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/create".to_owned(),
            body: None,
        },
        DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/abc/logs?follow=1&filters=bad".to_owned(),
            body: None,
        },
    ];
    for request in requests {
        let error = broker.handle(request).await.expect_err("refused request");
        assert!(
            matches!(
                error,
                BrokerError::Refused { .. } | BrokerError::Malformed { .. }
            ),
            "{error:?}"
        );
    }
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn exec_requests_are_validated_and_forwarded() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let broker = Layout::broker(&fake, layout.policy());

    let exec = DockerRequest {
        method: "POST".to_owned(),
        path: "/containers/abc/exec".to_owned(),
        body: Some(json!({
            "Cmd": ["/bin/sh", "-c", "echo hi"],
            "AttachStdout": true,
            "AttachStderr": true,
            "Tty": false,
            "Privileged": false
        })),
    };
    broker.handle(exec).await.expect("allowed exec");
    broker
        .handle(DockerRequest {
            method: "POST".to_owned(),
            path: "/exec/exec-1/start".to_owned(),
            body: Some(json!({ "Detach": false, "Tty": false })),
        })
        .await
        .expect("allowed exec start");

    let privileged = DockerRequest {
        method: "POST".to_owned(),
        path: "/containers/abc/exec".to_owned(),
        body: Some(json!({ "Cmd": ["/bin/sh"], "Privileged": true })),
    };
    let error = broker.handle(privileged).await.expect_err("refused exec");
    assert_eq!(refused_field(error), "Privileged");
    assert_eq!(fake.calls().len(), 2);
}

#[test]
fn policy_rejects_blank_relative_and_wildcard_only_entries() {
    let root = std::env::temp_dir();
    let error = BrokerPolicy::new(
        vec![PathBuf::from("relative/root")],
        vec!["pelican/*".to_owned()],
        vec!["leaf-*".to_owned()],
        Vec::new(),
        Vec::new(),
    )
    .expect_err("relative root");
    assert!(matches!(error, BrokerError::Refused { .. }));

    let error = BrokerPolicy::new(
        vec![root],
        vec!["*".to_owned()],
        vec!["leaf-*".to_owned()],
        Vec::new(),
        Vec::new(),
    )
    .expect_err("wildcard-only image");
    assert!(matches!(error, BrokerError::Refused { .. }));

    let error = BrokerPolicy::new(
        vec![std::env::temp_dir()],
        vec!["pelican/*".to_owned()],
        vec![" ".to_owned()],
        Vec::new(),
        Vec::new(),
    )
    .expect_err("blank network");
    assert!(matches!(
        error,
        BrokerError::Refused { .. } | BrokerError::Malformed { .. }
    ));
}

#[test]
fn requirements_declare_socket_only_daemon_access_and_unix_ipc() {
    assert_eq!(REQUIREMENTS.access, Access::DockerSocketOnly);
    assert_eq!(REQUIREMENTS.ipc, IpcTransport::UnixSocketOnly);
    assert_eq!(REQUIREMENTS.network, NetworkMode::None);
    assert_eq!(REQUIREMENTS.user, User::DedicatedDaemonAccess);
    let capabilities: &[Capability] = REQUIREMENTS.capabilities;
    assert_eq!(capabilities, &[]);
}
