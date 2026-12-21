//! File operations over Incus, with a fake daemon backed by a temp directory.
//!
//! The fake implements the file API's headers and byte bodies and the two exec
//! commands the provider uses (`mv` and `chmod`), so the contract proves the
//! provider's mapping without a live socket.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::files::{FileError, FileKind, FileProvider, RootPath};
use agent_core::kind::InstanceKind;
use agent_core::provider::{ExternalId, InstanceProvider};
use async_trait::async_trait;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusProvider, IncusStatus, IncusTransport, UrlFetcher,
};

/// A daemon that stores one instance's files in a temp directory.
#[derive(Clone)]
struct FakeIncus {
    root: Arc<PathBuf>,
    calls: Arc<Mutex<Vec<String>>>,
    last_exec: Arc<Mutex<i32>>,
}

impl FakeIncus {
    fn new(root: PathBuf) -> Self {
        Self {
            root: Arc::new(root),
            calls: Arc::new(Mutex::new(Vec::new())),
            last_exec: Arc::new(Mutex::new(0)),
        }
    }

    fn record(&self, call: String) {
        self.calls.lock().expect("not poisoned").push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("not poisoned").clone()
    }

    fn path(&self, logical: &str) -> PathBuf {
        self.root.join(logical.trim_start_matches('/'))
    }

    fn set_exec(&self, code: i32) {
        *self.last_exec.lock().expect("not poisoned") = code;
    }

    fn exec(&self, command: &[String]) {
        self.record(format!("exec {}", command.join(" ")));
        let code = match command.first().map(String::as_str) {
            Some("chmod") if command.len() == 3 => {
                let target = self.path(&command[2]);
                set_mode(&target, &command[1]).map_or(1, |()| 0)
            }
            Some("mv") if command.len() == 3 => {
                let source = self.path(&command[1]);
                let destination = self.path(&command[2]);
                if fs::symlink_metadata(&destination).is_ok() {
                    1
                } else {
                    fs::rename(source, destination).map_or(1, |()| 0)
                }
            }
            _ => 1,
        };
        self.set_exec(code);
    }
}

#[async_trait]
impl IncusTransport for FakeIncus {
    async fn create(&self, _request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        Ok(IncusOperation {
            id: "op-create".to_owned(),
        })
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        Ok(IncusInstance {
            name: name.to_owned(),
            status: IncusStatus::Running,
            memory_limit_mb: 512,
        })
    }

    async fn set_state(&self, _name: &str, _action: &str) -> Result<IncusOperation, IncusError> {
        Ok(IncusOperation {
            id: "op-state".to_owned(),
        })
    }

    async fn delete(&self, _name: &str) -> Result<IncusOperation, IncusError> {
        Ok(IncusOperation {
            id: "op-delete".to_owned(),
        })
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        match (method, path) {
            ("POST", "/networks") => Ok(serde_json::json!({ "metadata": {} })),
            ("DELETE", path) if path.starts_with("/networks/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("POST", path) if path.ends_with("/exec") => {
                let command: Vec<String> = body
                    .as_ref()
                    .and_then(|body| body.get("command"))
                    .and_then(serde_json::Value::as_array)
                    .map_or_default(|command| {
                        command
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    });
                self.exec(&command);
                Ok(serde_json::json!({
                    "operation": "/1.0/operations/op-exec",
                    "metadata": { "class": "task" },
                }))
            }
            ("GET", "/operations/op-exec") => {
                let code = *self.last_exec.lock().expect("not poisoned");
                Ok(serde_json::json!({
                    "metadata": {
                        "id": "op-exec",
                        "metadata": { "return": code },
                    },
                }))
            }
            ("GET", path) if path.starts_with("/instances/") => Ok(serde_json::json!({
                "metadata": { "status": "Running", "config": {} },
            })),
            _ => Err(IncusError::Refused {
                status: 501,
                detail: "the fake does not serve this operation".to_owned(),
            }),
        }
    }

    async fn file_request(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
    ) -> Result<IncusFileResponse, IncusError> {
        self.record(format!("{method} {path}"));
        let logical = file_query_path(path)?;
        let target = self.path(&logical);
        let headers: BTreeMap<String, String> = headers
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.clone()))
            .collect();
        let header = |name: &str| headers.get(name).map(String::as_str);

        match method {
            "GET" => {
                let meta = fs::symlink_metadata(&target).map_err(|_| not_found())?;
                let response_headers = response_headers(&meta);
                let body = if meta.is_dir() {
                    let mut names: Vec<String> = fs::read_dir(&target)
                        .map_err(|error| refused(500, &error.to_string()))?
                        .filter_map(std::result::Result::ok)
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .collect();
                    names.sort();
                    serde_json::to_vec(&serde_json::json!({
                        "type": "sync",
                        "status": "Success",
                        "status_code": 200,
                        "metadata": names,
                    }))
                    .map_err(|error| refused(500, &error.to_string()))?
                } else if meta.file_type().is_symlink() {
                    fs::read_link(&target)
                        .map_err(|error| refused(500, &error.to_string()))?
                        .to_string_lossy()
                        .into_owned()
                        .into_bytes()
                } else {
                    fs::read(&target).map_err(|error| refused(500, &error.to_string()))?
                };
                Ok(IncusFileResponse {
                    headers: response_headers,
                    body,
                })
            }
            "HEAD" => {
                let meta = fs::symlink_metadata(&target).map_err(|_| not_found())?;
                Ok(IncusFileResponse {
                    headers: response_headers(&meta),
                    body: Vec::new(),
                })
            }
            "POST" => {
                match header("x-incus-type").unwrap_or("file") {
                    "directory" => {
                        if fs::symlink_metadata(&target).is_err() {
                            fs::create_dir(&target)
                                .map_err(|error| refused(400, &error.to_string()))?;
                            if let Some(mode) = header("x-incus-mode") {
                                let _ = set_mode(&target, mode);
                            }
                        }
                    }
                    "symlink" => {
                        let link = String::from_utf8_lossy(body.as_deref().unwrap_or_default())
                            .into_owned();
                        std::os::unix::fs::symlink(link, &target)
                            .map_err(|error| refused(400, &error.to_string()))?;
                    }
                    _ => {
                        if target.is_dir() {
                            return Err(refused(400, "is a directory"));
                        }
                        let existed = fs::symlink_metadata(&target).is_ok();
                        fs::write(&target, body.unwrap_or_default())
                            .map_err(|error| refused(400, &error.to_string()))?;
                        if !existed && let Some(mode) = header("x-incus-mode") {
                            let _ = set_mode(&target, mode);
                        }
                    }
                }
                Ok(IncusFileResponse {
                    headers: BTreeMap::new(),
                    body: Vec::new(),
                })
            }
            "DELETE" => {
                let meta = fs::symlink_metadata(&target).map_err(|_| not_found())?;
                if meta.is_dir() {
                    fs::remove_dir_all(&target)
                        .map_err(|error| refused(500, &error.to_string()))?;
                } else {
                    fs::remove_file(&target).map_err(|error| refused(500, &error.to_string()))?;
                }
                Ok(IncusFileResponse {
                    headers: BTreeMap::new(),
                    body: Vec::new(),
                })
            }
            _ => Err(IncusError::Refused {
                status: 405,
                detail: "method not allowed".to_owned(),
            }),
        }
    }
}

fn not_found() -> IncusError {
    IncusError::Refused {
        status: 404,
        detail: "no such file".to_owned(),
    }
}

fn refused(status: u16, detail: &str) -> IncusError {
    IncusError::Refused {
        status,
        detail: detail.to_owned(),
    }
}

fn file_query_path(path: &str) -> Result<String, IncusError> {
    let query = path.split_once('?').map_or("", |(_, query)| query);
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(name, _)| name == "path")
        .map(|(_, value)| value.into_owned())
        .ok_or_else(|| refused(400, "missing path"))
}

fn response_headers(meta: &fs::Metadata) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    let kind = if meta.file_type().is_symlink() {
        "symlink"
    } else if meta.is_dir() {
        "directory"
    } else {
        "file"
    };
    headers.insert("x-incus-type".to_owned(), kind.to_owned());
    headers.insert(
        "x-incus-mode".to_owned(),
        format!("0{:03o}", meta.permissions().mode() & 0o777),
    );
    headers.insert(
        "x-incus-modified".to_owned(),
        "2026-12-17 21:00:00 +0000 UTC".to_owned(),
    );
    if meta.is_file() {
        headers.insert("content-length".to_owned(), meta.len().to_string());
    }
    headers
}

fn set_mode(path: &Path, mode: &str) -> Result<(), std::io::Error> {
    let bits = u32::from_str_radix(mode, 8).unwrap_or(0o644);
    fs::set_permissions(path, fs::Permissions::from_mode(bits))
}

struct FakeFetcher;

#[async_trait]
impl UrlFetcher for FakeFetcher {
    async fn fetch(&self, url: &str, _header: &str) -> Result<Vec<u8>, String> {
        Ok(format!("pulled from {url}").into_bytes())
    }
}

fn temp_directory(label: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("leaf-incus-files-{label}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&directory).expect("the test directory is created");
    directory
}

fn provider_with(fake: FakeIncus) -> IncusProvider {
    let transport: Arc<dyn IncusTransport> = Arc::new(fake);
    IncusProvider::new(Arc::new(IncusApi::new(transport))).with_url_fetcher(Arc::new(FakeFetcher))
}

#[tokio::test]
async fn the_file_contract_holds_for_a_container() {
    let root = temp_directory("contract");
    let provider = provider_with(FakeIncus::new(root.clone()));

    agent_core::files::run_file_contract(
        move || {
            let instance: Arc<dyn InstanceProvider> = Arc::new(provider.clone());
            let files: Arc<dyn FileProvider> = Arc::new(provider.clone());
            (instance, files)
        },
        InstanceKind::Container,
    )
    .await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn file_operations_use_the_file_and_exec_apis() {
    let root = temp_directory("api");
    let fake = FakeIncus::new(root.clone());
    let provider = provider_with(fake.clone());
    let id = ExternalId::new("c1");

    let hello = RootPath::parse("/hello.txt").expect("a valid path");
    provider
        .write_file(&id, &hello, b"hello world")
        .await
        .expect("written");
    let renamed = RootPath::parse("/renamed.txt").expect("a valid path");
    provider
        .rename_file(&id, &hello, &renamed)
        .await
        .expect("renamed");
    let chmodded = provider
        .chmod_file(&id, &renamed, "600")
        .await
        .expect("chmodded");
    assert_eq!(chmodded.permissions, "600");

    let listed = provider
        .list_files(&id, &RootPath::root())
        .await
        .expect("listed");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "renamed.txt");
    assert_eq!(listed[0].kind, FileKind::File);
    assert_eq!(listed[0].permissions, "600");

    let error = provider
        .list_files(&id, &RootPath::parse("/missing").expect("a valid path"))
        .await
        .expect_err("a missing directory is not found");
    assert!(matches!(error, FileError::NotFound(_)), "{error}");

    let calls = fake.calls();
    assert!(
        calls
            .iter()
            .any(|call| call.starts_with("POST /instances/leaf-c1/files?path=%2Fhello.txt")),
        "the file API receives the write: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|call| call == "exec chmod 600 /renamed.txt"),
        "chmod runs through exec: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|call| call == "exec mv /hello.txt /renamed.txt"),
        "rename runs through exec: {calls:?}"
    );
    let _ = fs::remove_dir_all(&root);
}
