//! Shared fakes and builders for the Incus executor tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use incus_executor::{ExecutorSettings, IncusExecutor};
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusInstance, IncusOperation, IncusStatus,
    IncusTransport,
};
use serde_json::{Value, json};

/// One call the fake transport observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Create(IncusCreateRequest),
    Wait(String),
    Get(String),
    SetState {
        name: String,
        action: String,
    },
    Delete(String),
    Request {
        method: String,
        path: String,
        body: Option<Value>,
    },
    RequestText {
        method: String,
        path: String,
    },
}

/// How the fake transport fails a call.
#[derive(Debug, Clone)]
pub enum ErrorSpec {
    Refused { status: u16, detail: String },
    Transport(String),
}

impl ErrorSpec {
    pub fn refused(status: u16, detail: &str) -> Self {
        Self::Refused {
            status,
            detail: detail.to_owned(),
        }
    }

    pub fn transport(detail: &str) -> Self {
        Self::Transport(detail.to_owned())
    }

    fn to_error(&self) -> IncusError {
        match self {
            Self::Refused { status, detail } => IncusError::Refused {
                status: *status,
                detail: detail.clone(),
            },
            Self::Transport(detail) => IncusError::Transport(detail.clone()),
        }
    }
}

#[derive(Default)]
struct FakeState {
    calls: Vec<Recorded>,
    create_error: Option<ErrorSpec>,
    wait_error: Option<ErrorSpec>,
    get_error: Option<ErrorSpec>,
    set_state_error: Option<ErrorSpec>,
    delete_error: Option<ErrorSpec>,
    request_error: Option<ErrorSpec>,
    get_status: Option<IncusStatus>,
    instances: Vec<Value>,
    pools: Vec<Value>,
    pool_sources: BTreeMap<String, String>,
}

/// A transport that records every call and answers from a table.
#[derive(Clone, Default)]
pub struct FakeIncus {
    state: Arc<Mutex<FakeState>>,
}

impl FakeIncus {
    fn lock(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().expect("not poisoned")
    }

    pub fn calls(&self) -> Vec<Recorded> {
        self.lock().calls.clone()
    }

    pub fn set_instance_status(&self, status: IncusStatus) {
        self.lock().get_status = Some(status);
    }

    pub fn set_instances(&self, instances: Vec<Value>) {
        self.lock().instances = instances;
    }

    pub fn set_pools(&self, pools: Vec<Value>) {
        self.lock().pools = pools;
    }

    pub fn set_pool_source(&self, name: &str, source: &str) {
        self.lock()
            .pool_sources
            .insert(name.to_owned(), source.to_owned());
    }

    pub fn fail_create(&self, error: ErrorSpec) {
        self.lock().create_error = Some(error);
    }

    pub fn fail_wait(&self, error: ErrorSpec) {
        self.lock().wait_error = Some(error);
    }

    pub fn fail_get(&self, error: ErrorSpec) {
        self.lock().get_error = Some(error);
    }

    pub fn fail_set_state(&self, error: ErrorSpec) {
        self.lock().set_state_error = Some(error);
    }

    pub fn fail_delete(&self, error: ErrorSpec) {
        self.lock().delete_error = Some(error);
    }

    pub fn fail_request(&self, error: ErrorSpec) {
        self.lock().request_error = Some(error);
    }
}

#[async_trait]
impl IncusTransport for FakeIncus {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::Create(request.clone()));
        if let Some(error) = &state.create_error {
            return Err(error.to_error());
        }
        Ok(IncusOperation {
            id: "op-create".to_owned(),
        })
    }

    async fn wait(&self, operation: &str) -> Result<(), IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::Wait(operation.to_owned()));
        if let Some(error) = &state.wait_error {
            return Err(error.to_error());
        }
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::Get(name.to_owned()));
        if let Some(error) = &state.get_error {
            return Err(error.to_error());
        }
        Ok(IncusInstance {
            name: name.to_owned(),
            status: state.get_status.unwrap_or(IncusStatus::Running),
            memory_limit_mb: 512,
        })
    }

    async fn set_state(&self, name: &str, action: &str) -> Result<IncusOperation, IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::SetState {
            name: name.to_owned(),
            action: action.to_owned(),
        });
        if let Some(error) = &state.set_state_error {
            return Err(error.to_error());
        }
        Ok(IncusOperation {
            id: format!("op-{action}"),
        })
    }

    async fn delete(&self, name: &str) -> Result<IncusOperation, IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::Delete(name.to_owned()));
        if let Some(error) = &state.delete_error {
            return Err(error.to_error());
        }
        Ok(IncusOperation {
            id: "op-delete".to_owned(),
        })
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, IncusError> {
        let mut state = self.lock();
        state.calls.push(Recorded::Request {
            method: method.to_owned(),
            path: path.to_owned(),
            body,
        });
        if let Some(error) = &state.request_error {
            return Err(error.to_error());
        }
        match (method, path) {
            ("GET", "/storage-pools?recursion=1") => {
                Ok(json!({ "type": "sync", "status": "Success", "metadata": state.pools }))
            }
            ("GET", "/instances?recursion=1") => {
                Ok(json!({ "type": "sync", "status": "Success", "metadata": state.instances }))
            }
            ("GET", path) if path.starts_with("/storage-pools/") => {
                let name = path.trim_start_matches("/storage-pools/");
                match state.pool_sources.get(name) {
                    Some(source) => Ok(json!({
                        "type": "sync",
                        "status": "Success",
                        "metadata": {
                            "name": name,
                            "driver": "dir",
                            "config": { "source": source },
                        },
                    })),
                    None => Err(IncusError::Refused {
                        status: 404,
                        detail: "not found".to_owned(),
                    }),
                }
            }
            _ => Ok(json!({ "type": "sync", "status": "Success", "metadata": null })),
        }
    }

    async fn request_text(&self, method: &str, path: &str) -> Result<String, IncusError> {
        self.lock().calls.push(Recorded::RequestText {
            method: method.to_owned(),
            path: path.to_owned(),
        });
        Ok(String::new())
    }
}

/// A tempdir layout with a data root, a state directory, and a socket path.
pub struct Layout {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub state_dir: PathBuf,
    pub socket_path: PathBuf,
}

impl Layout {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("data");
        let state_dir = dir.path().join("state");
        let socket_path = dir.path().join("incus.sock");
        std::fs::create_dir_all(&root).expect("data root");
        std::fs::create_dir_all(&state_dir).expect("state dir");
        Self {
            _dir: dir,
            root,
            state_dir,
            socket_path,
        }
    }

    pub fn settings(&self) -> ExecutorSettings {
        ExecutorSettings::new(
            self.socket_path.clone(),
            self.state_dir.clone(),
            vec![self.root.clone()],
        )
        .expect("valid settings")
    }

    pub fn source(&self, name: &str) -> String {
        self.root.join(name).display().to_string()
    }
}

/// An executor over the fake transport and the layout's settings.
pub fn executor(fake: &FakeIncus, settings: ExecutorSettings) -> IncusExecutor {
    let transport: Arc<dyn IncusTransport> = Arc::new(fake.clone());
    IncusExecutor::new(IncusApi::new(transport), settings)
}

/// The canonical form of a path that exists.
pub fn canonical(path: &Path) -> String {
    std::fs::canonicalize(path)
        .expect("canonical path")
        .display()
        .to_string()
}
