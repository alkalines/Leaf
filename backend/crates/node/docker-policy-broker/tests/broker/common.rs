//! Shared fakes and builders for the Docker policy broker tests.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use docker_policy_broker::{
    BrokerError, BrokerPolicy, DockerPolicyBroker, DockerRequest, DockerResponse, DockerTransport,
};
use serde_json::{Value, json};

/// One call the fake transport observed.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedCall {
    /// HTTP method.
    pub method: String,
    /// Request path including the query string.
    pub path: String,
    /// Request body, if any.
    pub body: Option<Value>,
}

#[derive(Default)]
struct FakeState {
    calls: Vec<RecordedCall>,
    response: Option<DockerResponse>,
    error: Option<BrokerError>,
}

/// A transport that records every call and answers from a fixed response.
#[derive(Clone, Default)]
pub struct FakeDocker {
    state: Arc<Mutex<FakeState>>,
}

impl FakeDocker {
    /// Build an empty fake transport.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the response every call answers with.
    pub fn set_response(&self, response: DockerResponse) {
        self.state.lock().expect("lock").response = Some(response);
    }

    /// Set the error every call fails with.
    pub fn set_error(&self, error: BrokerError) {
        self.state.lock().expect("lock").error = Some(error);
    }

    /// The calls the broker forwarded to this transport.
    #[must_use]
    pub fn calls(&self) -> Vec<RecordedCall> {
        self.state.lock().expect("lock").calls.clone()
    }
}

#[async_trait]
impl DockerTransport for FakeDocker {
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<DockerResponse, BrokerError> {
        let mut state = self.state.lock().expect("lock");
        state.calls.push(RecordedCall {
            method: method.to_owned(),
            path: path.to_owned(),
            body,
        });
        if let Some(error) = state.error.clone() {
            return Err(error);
        }
        Ok(state.response.clone().unwrap_or_else(|| DockerResponse {
            status: 200,
            body: json!({ "Id": "container-1" }),
        }))
    }
}

/// A tempdir layout with allowed workload roots and an outside directory.
pub struct Layout {
    _temp: tempfile::TempDir,
    /// The canonicalized allowed workload root.
    pub root: PathBuf,
    /// A directory outside the allowed roots.
    pub outside: PathBuf,
    /// The broker socket path inside the tempdir.
    pub socket_path: PathBuf,
}

impl Layout {
    /// Create the layout.
    #[must_use]
    pub fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("roots/volumes");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).expect("mkdir root");
        std::fs::create_dir_all(&outside).expect("mkdir outside");
        let socket_path = temp.path().join("docker-broker.sock");
        Self {
            _temp: temp,
            root: std::fs::canonicalize(&root).expect("canonical root"),
            outside: std::fs::canonicalize(&outside).expect("canonical outside"),
            socket_path,
        }
    }

    /// A policy with the standard test allowlists and no devices.
    #[must_use]
    pub fn policy(&self) -> BrokerPolicy {
        self.policy_with(Vec::new(), vec!["NET_BIND_SERVICE".to_owned()])
    }

    /// A policy with explicit device and capability allowlists.
    #[must_use]
    pub fn policy_with(&self, devices: Vec<String>, capabilities: Vec<String>) -> BrokerPolicy {
        BrokerPolicy::new(
            vec![self.root.clone()],
            vec!["ghcr.io/pelican-eggs/*".to_owned(), "pelican/*".to_owned()],
            vec![
                "ip-*".to_owned(),
                "leaf-*".to_owned(),
                "leaf-install".to_owned(),
            ],
            devices,
            capabilities,
        )
        .expect("valid policy")
    }

    /// A broker over the fake transport and the given policy.
    #[must_use]
    pub fn broker(fake: &FakeDocker, policy: BrokerPolicy) -> DockerPolicyBroker {
        DockerPolicyBroker::new(policy, Arc::new(fake.clone()))
    }
}

/// A container create request with the standard name query.
#[must_use]
pub fn create_request(body: Value) -> DockerRequest {
    DockerRequest {
        method: "POST".to_owned(),
        path: "/containers/create?name=leaf-test".to_owned(),
        body: Some(body),
    }
}

/// A bind mount from the allowed workload root into the container.
#[must_use]
pub fn allowed_mount(layout: &Layout) -> Value {
    json!({
        "Type": "bind",
        "Source": layout.root.join("server-1").to_string_lossy(),
        "Target": "/mnt/server",
        "ReadOnly": false
    })
}

/// A host config on an allowed network with one allowed bind mount.
#[must_use]
pub fn allowed_host_config(layout: &Layout) -> Value {
    json!({
        "NetworkMode": "leaf-abc",
        "Mounts": [allowed_mount(layout)],
        "ReadonlyRootfs": true,
        "SecurityOpt": ["no-new-privileges"],
        "CapDrop": []
    })
}

/// A container create body using the allowed host config.
#[must_use]
pub fn allowed_create(layout: &Layout) -> Value {
    json!({
        "Image": "pelican/rust:1",
        "Cmd": ["/bin/sh"],
        "Env": ["SERVER_MEMORY=1024"],
        "HostConfig": allowed_host_config(layout)
    })
}
