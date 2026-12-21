//! The capability contracts over Incus, with a fake transport.
//!
//! The fake stands in for the daemon: it answers the REST calls the capability
//! providers make and records every request, so the contract suites prove the
//! provider's mapping without a live socket.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::backups::{
    BackupProvider, BackupStatus, BackupStore, CreateBackupRequest, DeleteBackupRequest,
    DownloadBackupRequest, RecordingBackupSink, RestoreBackupRequest, STORE_NODE_LOCAL,
    run_backup_contract,
};
use agent_core::capabilities::{CapabilityOperation, CapabilityScope, CapabilityState};
use agent_core::console::{ConsoleProvider, run_console_contract};
use agent_core::firewall::instance_network_name;
use agent_core::kind::InstanceKind;
use agent_core::lifecycle::{
    LifecycleProvider, MigrateDiskRequest, MigrateRequest, run_lifecycle_contract,
};
use agent_core::media::{MediaProvider, OsImage, run_media_contract};
use agent_core::network::run_network_contract;
use agent_core::passthrough::run_passthrough_contract;
use agent_core::provider::{ExternalId, InstanceProvider, RecordingSink};
use agent_core::storage::run_storage_contract;
use agent_core::transfer::{ExportRequest, ImportRequest, TransferProvider};
use agent_core::{NodeRuntime, ProviderRegistry};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusProvider, IncusStatus, IncusTransport, UrlFetcher,
};
/// One request the fake recorded: method, path, and optional JSON body.
type Recorded = (String, String, Option<serde_json::Value>);

/// A daemon that answers the capability endpoints from canned JSON.
#[derive(Clone)]
struct FakeIncus {
    requests: Arc<Mutex<Vec<Recorded>>>,
    instance: Arc<Mutex<serde_json::Value>>,
    backups: Arc<Mutex<BTreeMap<String, Vec<String>>>>,
    missing_instances: Arc<Mutex<Vec<String>>>,
    images: Arc<Mutex<Vec<serde_json::Value>>>,
    export_started: Option<Arc<tokio::sync::Notify>>,
    export_release: Option<Arc<tokio::sync::Notify>>,
}

impl Default for FakeIncus {
    fn default() -> Self {
        Self {
            requests: Arc::default(),
            instance: Arc::new(Mutex::new(serde_json::json!({
                "metadata": { "status": "Running", "config": {} },
            }))),
            backups: Arc::default(),
            missing_instances: Arc::default(),
            images: Arc::new(Mutex::new(vec![serde_json::json!({
                "fingerprint": "abc",
                "aliases": [{ "name": "alpine" }],
                "size": 1024,
            })])),
            export_started: None,
            export_release: None,
        }
    }
}

impl FakeIncus {
    fn record(&self, method: &str, path: &str, body: Option<serde_json::Value>) {
        self.requests.lock().expect("not poisoned").push((
            method.to_owned(),
            path.to_owned(),
            body,
        ));
    }

    fn with_instance(self, metadata: serde_json::Value) -> Self {
        *self.instance.lock().expect("not poisoned") = metadata;
        self
    }

    fn with_missing_instance(self, name: &str) -> Self {
        self.missing_instances
            .lock()
            .expect("not poisoned")
            .push(name.to_owned());
        self
    }

    fn with_image_alias(self, alias: &str, fingerprint: &str) -> Self {
        self.images
            .lock()
            .expect("not poisoned")
            .push(serde_json::json!({
                "fingerprint": fingerprint,
                "aliases": [{ "name": alias }],
                "size": 1024,
            }));
        self
    }

    fn recorded(&self) -> Vec<Recorded> {
        self.requests.lock().expect("not poisoned").clone()
    }

    fn missing(&self, name: &str) -> bool {
        self.missing_instances
            .lock()
            .expect("not poisoned")
            .iter()
            .any(|missing| missing == name)
    }

    fn instance_missing(&self, path: &str) -> bool {
        let Some(rest) = path.strip_prefix("/instances/") else {
            return false;
        };
        let instance = rest.split(['/', '?']).next().unwrap_or_default();
        self.missing(instance)
    }

    fn has_backup(&self, instance: &str, backup: &str) -> bool {
        self.backups
            .lock()
            .expect("not poisoned")
            .get(instance)
            .is_some_and(|names| names.iter().any(|name| name == backup))
    }

    fn add_backup(&self, instance: &str, backup: &str) -> bool {
        let mut backups = self.backups.lock().expect("not poisoned");
        let names = backups.entry(instance.to_owned()).or_default();
        if names.iter().any(|name| name == backup) {
            return false;
        }
        names.push(backup.to_owned());
        true
    }

    fn remove_backup(&self, instance: &str, backup: &str) -> bool {
        let mut backups = self.backups.lock().expect("not poisoned");
        let Some(names) = backups.get_mut(instance) else {
            return false;
        };
        let before = names.len();
        names.retain(|name| name != backup);
        names.len() != before
    }

    fn backup_request(
        &self,
        method: &str,
        path: &str,
        instance: &str,
        backup: Option<&str>,
        body: Option<&serde_json::Value>,
    ) -> Option<Result<serde_json::Value, IncusError>> {
        let refused = |status: u16, detail: &str| {
            Some(Err(IncusError::Refused {
                status,
                detail: detail.to_owned(),
            }))
        };
        match (method, backup) {
            ("POST", None) => {
                let name = body
                    .and_then(|body| body.get("name"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                if !self.add_backup(instance, name) {
                    return refused(409, "the backup already exists");
                }
                Some(Ok(serde_json::json!({
                    "operation": "/1.0/operations/op-backup",
                })))
            }
            ("GET", None) => {
                let names = self
                    .backups
                    .lock()
                    .expect("not poisoned")
                    .get(instance)
                    .cloned()
                    .unwrap_or_default();
                let metadata: Vec<serde_json::Value> = names
                    .into_iter()
                    .map(|name| serde_json::json!({ "name": name, "instance_only": true }))
                    .collect();
                Some(Ok(serde_json::json!({ "metadata": metadata })))
            }
            ("POST", Some(backup)) if path.ends_with("?action=restore") => {
                if !self.has_backup(instance, backup) {
                    return refused(404, "no such backup");
                }
                Some(Ok(serde_json::json!({
                    "operation": "/1.0/operations/op-restore",
                })))
            }
            ("DELETE", Some(backup)) => {
                if !self.remove_backup(instance, backup) {
                    return refused(404, "no such backup");
                }
                Some(Ok(serde_json::json!({ "metadata": {} })))
            }
            ("GET", Some(backup)) => {
                if !self.has_backup(instance, backup) {
                    return refused(404, "no such backup");
                }
                Some(Ok(serde_json::json!({
                    "metadata": { "name": backup, "instance_only": true },
                })))
            }
            _ => None,
        }
    }
}

/// Split `/instances/{instance}/backups[/{backup}...]` into its parts.
fn backup_path(path: &str) -> Option<(&str, Option<&str>)> {
    let rest = path.strip_prefix("/instances/")?;
    let (instance, tail) = rest.split_once("/backups")?;
    let backup = tail
        .strip_prefix('/')
        .and_then(|tail| tail.split(['/', '?']).next())
        .filter(|backup| !backup.is_empty());
    Some((instance, backup))
}

#[async_trait]
impl IncusTransport for FakeIncus {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        self.record("CREATE", &request.name, None);
        Ok(IncusOperation {
            id: "op-create".to_owned(),
        })
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        if self.missing(name) {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }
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

    async fn delete(&self, name: &str) -> Result<IncusOperation, IncusError> {
        if self.missing(name) {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }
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
        self.record(method, path, body.clone());
        if self.instance_missing(path) {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }
        if let Some((instance, backup)) = backup_path(path)
            && let Some(answer) = self.backup_request(method, path, instance, backup, body.as_ref())
        {
            return answer;
        }
        if method == "PUT"
            && path.ends_with("/state")
            && let Some(action) = body
                .as_ref()
                .and_then(|body| body.get("action"))
                .and_then(serde_json::Value::as_str)
        {
            let status = if action == "start" {
                "Running"
            } else {
                "Stopped"
            };
            let mut instance = self.instance.lock().expect("not poisoned");
            if let Some(metadata) = instance.get_mut("metadata") {
                metadata["status"] = serde_json::json!(status);
            }

            return Ok(serde_json::json!({ "metadata": {} }));
        }
        match (method, path) {
            ("GET", "") => Ok(serde_json::json!({
                "metadata": { "environment": { "architectures": ["x86_64"], "kernel_architecture": "x86_64" } },
            })),
            ("POST", "/networks") => Ok(serde_json::json!({ "metadata": {} })),
            ("DELETE", path) if path.starts_with("/networks/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("GET", "/images?recursion=1") => Ok(serde_json::json!({
                "metadata": self.images.lock().expect("not poisoned").clone(),
            })),
            ("POST", "/images") => Ok(serde_json::json!({
                "metadata": { "fingerprint": "abc" },
            })),
            ("POST", "/storage-pools/leaf/volumes/custom") => Ok(serde_json::json!({
                "metadata": { "name": "contract.iso" },
            })),
            ("GET", "/storage-pools?recursion=1") => Ok(serde_json::json!({
                "metadata": [{ "name": "leaf", "driver": "dir", "total": 100, "used": 10 }],
            })),
            ("GET", "/storage-pools/leaf/volumes/custom?recursion=1") => Ok(serde_json::json!({
                "metadata": [],
            })),
            ("POST", "/storage-pools/contract/volumes/custom") => Ok(serde_json::json!({
                "metadata": { "name": "contract-vol" },
            })),
            ("PUT", "/storage-pools/contract/volumes/custom/contract-vol") => {
                Ok(serde_json::json!({
                    "metadata": {},
                }))
            }
            ("GET", path) if path.starts_with("/instances/") => {
                Ok(self.instance.lock().expect("not poisoned").clone())
            }
            ("POST", path) if path.ends_with("/exec") => Ok(serde_json::json!({
                "operation": "/1.0/operations/op-exec",
                "metadata": { "class": "task" },
            })),
            ("GET", "/operations/op-exec") => Ok(serde_json::json!({
                "metadata": {
                    "id": "op-exec",
                    "metadata": {
                        "return": 7,
                        "output": {
                            "1": "/1.0/instances/leaf-c1/logs/exec-output/exec_1.stdout",
                            "2": "/1.0/instances/leaf-c1/logs/exec-output/exec_1.stderr",
                        },
                    },
                },
            })),
            ("PATCH", path) if path.starts_with("/instances/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("POST", path) if path.starts_with("/instances/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("PUT", path) if path.starts_with("/instances/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("DELETE", _) => Ok(serde_json::json!({ "metadata": {} })),
            _ => Err(IncusError::Refused {
                status: 501,
                detail: "the fake does not serve this operation".to_owned(),
            }),
        }
    }

    async fn request_text(&self, method: &str, path: &str) -> Result<String, IncusError> {
        self.record(method, path, None);
        if path.ends_with("exec_1.stdout") {
            Ok("hello\n".to_owned())
        } else if path.ends_with("exec_1.stderr") {
            Ok("warning\n".to_owned())
        } else {
            Err(IncusError::Refused {
                status: 404,
                detail: "no such log".to_owned(),
            })
        }
    }

    async fn file_request(
        &self,
        method: &str,
        path: &str,
        _headers: &[(String, String)],
        _body: Option<Vec<u8>>,
    ) -> Result<IncusFileResponse, IncusError> {
        self.record(method, path, None);
        if self.instance_missing(path) {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }
        if method == "GET" && path.ends_with("/export") {
            let Some((instance, Some(backup))) = backup_path(path) else {
                return Err(IncusError::Refused {
                    status: 404,
                    detail: "no such backup".to_owned(),
                });
            };
            if !self.has_backup(instance, backup) {
                return Err(IncusError::Refused {
                    status: 404,
                    detail: "no such backup".to_owned(),
                });
            }
            if let Some(started) = &self.export_started {
                started.notify_one();
            }
            if let Some(release) = &self.export_release {
                release.notified().await;
            }
            Ok(IncusFileResponse {
                headers: BTreeMap::new(),
                body: b"archive-bytes".to_vec(),
            })
        } else if method == "POST" && path == "/instances" {
            Ok(IncusFileResponse {
                headers: BTreeMap::new(),
                body: br#"{"operation":"/1.0/operations/op-import"}"#.to_vec(),
            })
        } else {
            Err(IncusError::Refused {
                status: 404,
                detail: "no such file".to_owned(),
            })
        }
    }
}

fn provider() -> IncusProvider {
    provider_with(FakeIncus::default())
}

fn provider_with(fake: FakeIncus) -> IncusProvider {
    let transport: Arc<dyn IncusTransport> = Arc::new(fake);
    IncusProvider::new(Arc::new(IncusApi::new(transport)))
}

#[tokio::test]
async fn the_media_contract_holds_over_the_fake_transport() {
    run_media_contract(|| {
        let provider: Arc<dyn agent_core::MediaProvider> = Arc::new(provider());
        provider
    })
    .await;
}

struct FakeFetcher {
    body: Result<Vec<u8>, String>,
}

#[async_trait]
impl UrlFetcher for FakeFetcher {
    async fn fetch(&self, _url: &str, _header: &str) -> Result<Vec<u8>, String> {
        self.body.clone()
    }
}

fn catalog_body() -> Vec<u8> {
    serde_json::json!({
        "products": {
            "debian:12:amd64:default": {
                "arch": "amd64",
                "os": "debian",
                "release": "12",
                "release_title": "Bookworm",
                "variant": "default",
                "aliases": "debian/bookworm,debian/12",
                "versions": {
                    "20240101": {
                        "items": {
                            "disk-kvm.img": { "ftype": "disk-kvm.img" },
                            "root.tar.xz": { "ftype": "root.tar.xz" }
                        }
                    }
                }
            },
            "debian:12:arm64:default": {
                "arch": "arm64",
                "os": "debian",
                "release": "12",
                "release_title": "Bookworm",
                "variant": "default",
                "aliases": "debian/12",
                "versions": {
                    "20240101": {
                        "items": {
                            "disk-kvm.img": { "ftype": "disk-kvm.img" }
                        }
                    }
                }
            },
            "alpine:3.22:amd64:default": {
                "arch": "amd64",
                "os": "alpine",
                "release": "3.22",
                "release_title": "",
                "variant": "default",
                "aliases": "alpine/3.22",
                "versions": {
                    "20240701": {
                        "items": {
                            "squashfs": { "ftype": "squashfs" }
                        }
                    }
                }
            }
        }
    })
    .to_string()
    .into_bytes()
}

#[tokio::test]
async fn list_os_images_filters_the_catalog_to_the_node_architecture() {
    let fake = FakeIncus::default();
    let transport: Arc<dyn IncusTransport> = Arc::new(fake.clone());
    let provider = IncusProvider::new(Arc::new(IncusApi::new(transport))).with_url_fetcher(
        Arc::new(FakeFetcher {
            body: Ok(catalog_body()),
        }),
    );

    assert!(provider.supports_os_images());
    let images = provider.list_os_images().await.expect("the catalog lists");

    assert_eq!(
        images,
        vec![
            OsImage {
                alias: "alpine/3.22".to_owned(),
                distribution: "alpine".to_owned(),
                release: "3.22".to_owned(),
                variant: "default".to_owned(),
                architecture: "amd64".to_owned(),
                vm: false,
                container: true,
            },
            OsImage {
                alias: "debian/12".to_owned(),
                distribution: "debian".to_owned(),
                release: "Bookworm".to_owned(),
                variant: "default".to_owned(),
                architecture: "amd64".to_owned(),
                vm: true,
                container: true,
            },
        ]
    );
    let recorded = fake.recorded();
    assert!(
        recorded
            .iter()
            .any(|(method, path, _)| method == "GET" && path.is_empty())
    );
}

#[tokio::test]
async fn list_os_images_maps_a_fetch_failure_to_unavailable() {
    let provider = provider().with_url_fetcher(Arc::new(FakeFetcher {
        body: Err("the catalog host is offline".to_owned()),
    }));

    let error = provider
        .list_os_images()
        .await
        .expect_err("the catalog cannot be fetched");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error:?}");
}

#[tokio::test]
async fn list_os_images_maps_a_parse_failure_to_unavailable() {
    let provider = provider().with_url_fetcher(Arc::new(FakeFetcher {
        body: Ok(b"not json".to_vec()),
    }));

    let error = provider
        .list_os_images()
        .await
        .expect_err("the catalog cannot be parsed");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error:?}");
}

#[tokio::test]
async fn deleting_a_missing_instance_still_removes_its_network() {
    let fake = FakeIncus::default().with_missing_instance("leaf-gone");
    let provider = provider_with(fake.clone());

    provider
        .delete(&ExternalId::new("gone"))
        .await
        .expect("deleting an already-missing instance succeeds");

    let network = instance_network_name("gone").expect("the instance network name");
    let recorded = fake.recorded();
    assert!(recorded.iter().any(|(method, path, _)| {
        method == "DELETE" && path == &format!("/networks/{network}")
    }));
}

#[tokio::test]
async fn exec_runs_the_command_and_reads_the_recorded_output() {
    use agent_core::exec::ExecProvider;
    use agent_core::provider::ExternalId;

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    let output = provider
        .exec(
            &ExternalId::new("c1"),
            &["sh".to_owned(), "-c".to_owned(), "echo hello".to_owned()],
        )
        .await
        .expect("the command ran");

    assert_eq!(output.exit_code, 7);
    assert_eq!(output.stdout, "hello\n");
    assert_eq!(output.stderr, "warning\n");
    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/instances/leaf-c1/exec")
        .expect("the exec is posted to the prefixed instance name");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["command"][0], "sh");
    assert_eq!(body["record-output"], true);
    assert_eq!(body["wait-for-websocket"], false);
    assert!(
        recorded.iter().any(|(method, path, _)| {
            method == "GET" && path == "/instances/leaf-c1/logs/exec-output/exec_1.stdout"
        }),
        "the recorded stdout log is read: {recorded:?}"
    );
}

#[tokio::test]
async fn template_download_creates_the_alias_with_the_image() {
    use agent_core::media::{MediaDownload, MediaKind, MediaProvider};
    use agent_core::provider::{ExternalId, RecordingSink};

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    provider
        .download_media(
            MediaDownload {
                kind: MediaKind::Template,
                id: ExternalId::new("ubuntu-24.qcow2"),
                name: "ubuntu-24.qcow2".to_owned(),
                source: "https://example.invalid/ubuntu.qcow2".to_owned(),
                source_kind: "url".to_owned(),
                instance_kind: None,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("template downloaded");

    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/images")
        .expect("the image is created");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["aliases"][0]["name"], "ubuntu-24.qcow2");
    assert_eq!(
        body["source"]["url"],
        "https://example.invalid/ubuntu.qcow2"
    );
    assert_eq!(body["source"]["type"], "url");
}

#[tokio::test]
async fn template_download_pulls_an_incus_image_alias() {
    use agent_core::media::{MediaDownload, MediaKind, MediaProvider};
    use agent_core::provider::{ExternalId, RecordingSink};

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    provider
        .download_media(
            MediaDownload {
                kind: MediaKind::Template,
                id: ExternalId::new("debian-12"),
                name: "debian-12".to_owned(),
                source: "debian/12".to_owned(),
                source_kind: "incus".to_owned(),
                instance_kind: None,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("template downloaded");

    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/images")
        .expect("the image is created");
    let body = body.as_ref().expect("a body");
    assert_eq!(
        body,
        &serde_json::json!({
            "aliases": [{ "name": "debian-12" }],
            "source": {
                "type": "image",
                "mode": "pull",
                "protocol": "simplestreams",
                "server": "https://images.linuxcontainers.org",
                "alias": "debian/12",
            },
        })
    );
}

#[tokio::test]
async fn a_vm_template_download_requests_the_virtual_machine_image() {
    use agent_core::InstanceKind;
    use agent_core::media::{MediaDownload, MediaKind, MediaProvider};
    use agent_core::provider::{ExternalId, RecordingSink};

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    provider
        .download_media(
            MediaDownload {
                kind: MediaKind::Template,
                id: ExternalId::new("alpine-3.22"),
                name: "alpine-3.22".to_owned(),
                source: "alpine/3.22".to_owned(),
                source_kind: "incus".to_owned(),
                instance_kind: Some(InstanceKind::Vm),
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("template downloaded");

    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/images")
        .expect("the image is created");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["source"]["alias"], "alpine/3.22");
    assert_eq!(body["source"]["image_type"], "virtual-machine");
}

#[tokio::test]
async fn a_container_template_download_requests_the_container_image() {
    use agent_core::InstanceKind;
    use agent_core::media::{MediaDownload, MediaKind, MediaProvider};
    use agent_core::provider::{ExternalId, RecordingSink};

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    provider
        .download_media(
            MediaDownload {
                kind: MediaKind::Template,
                id: ExternalId::new("alpine-3.22-rootfs"),
                name: "alpine-3.22-rootfs".to_owned(),
                source: "alpine/3.22".to_owned(),
                source_kind: "incus".to_owned(),
                instance_kind: Some(InstanceKind::Container),
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("template downloaded");

    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/images")
        .expect("the image is created");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["source"]["image_type"], "container");
}

#[tokio::test]
async fn the_storage_contract_holds_over_the_fake_transport() {
    run_storage_contract(|| {
        let provider: Arc<dyn agent_core::StorageProvider> = Arc::new(provider());
        provider
    })
    .await;
}

#[tokio::test]
async fn the_lifecycle_network_console_and_passthrough_contracts_hold() {
    run_lifecycle_contract(|| {
        let provider: Arc<dyn agent_core::LifecycleProvider> = Arc::new(provider());
        provider
    })
    .await;
    run_network_contract(|| {
        let provider: Arc<dyn agent_core::NetworkProvider> = Arc::new(provider());
        provider
    })
    .await;
    run_console_contract(|| {
        let provider: Arc<dyn agent_core::ConsoleProvider> = Arc::new(provider());
        provider
    })
    .await;
    run_passthrough_contract(|| {
        let provider: Arc<dyn agent_core::PassthroughProvider> = Arc::new(provider());
        provider
    })
    .await;
}

#[tokio::test]
async fn deleting_a_template_removes_the_image_behind_its_alias() {
    use agent_core::media::{MediaKind, MediaProvider};
    use agent_core::provider::ExternalId;

    let fake = FakeIncus::default().with_image_alias("Ubuntu 22.04", "def456");
    let provider = provider_with(fake.clone());

    provider
        .delete_media(MediaKind::Template, &ExternalId::new("Ubuntu 22.04"))
        .await
        .expect("the template is removed by its alias");

    let recorded = fake.recorded();
    assert!(
        recorded
            .iter()
            .any(|(method, path, _)| method == "DELETE" && path == "/images/def456"),
        "the image behind the alias is deleted: {recorded:?}"
    );
}

#[tokio::test]
async fn deleting_an_unknown_template_is_not_found() {
    use agent_core::media::{MediaKind, MediaProvider};
    use agent_core::provider::ExternalId;

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    let error = provider
        .delete_media(MediaKind::Template, &ExternalId::new("missing-template"))
        .await
        .expect_err("no image carries that alias");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error:?}");
    assert!(
        !fake
            .recorded()
            .iter()
            .any(|(method, path, _)| method == "DELETE" && path.starts_with("/images/")),
        "nothing is deleted for an unknown template"
    );
}

#[tokio::test]
async fn migration_targets_the_destination_member_in_the_query() {
    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    let progress: Box<dyn agent_core::provider::ProgressSink> = Box::new(RecordingSink::default());
    provider
        .migrate(
            &ExternalId::new("abc"),
            MigrateRequest {
                target_node: "node-b".to_owned(),
                live: true,
                disk_only: false,
                pool: None,
                format: None,
            },
            progress,
        )
        .await
        .expect("migrate accepted");

    let recorded = fake.recorded();
    let (method, path, body) = recorded.last().expect("a request");
    assert_eq!(method, "POST");
    assert_eq!(path, "/instances/leaf-abc?target=node-b");
    assert_eq!(
        body,
        &Some(serde_json::json!({
            "name": "leaf-abc",
            "migration": true,
            "live": true,
        }))
    );
}

#[tokio::test]
async fn a_disk_move_posts_the_destination_pool_to_the_instance() {
    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    provider
        .migrate_disk(
            &ExternalId::new("abc"),
            MigrateDiskRequest {
                from_pool: "leaf".to_owned(),
                to_pool: "leaf2".to_owned(),
                format: None,
            },
        )
        .await
        .expect("disk move accepted");

    let recorded = fake.recorded();
    let (method, path, body) = recorded.last().expect("a request");
    assert_eq!(method, "POST");
    assert_eq!(path, "/instances/leaf-abc");
    assert_eq!(
        body,
        &Some(serde_json::json!({ "migration": true, "pool": "leaf2" }))
    );
}

#[tokio::test]
async fn open_vnc_on_a_stopped_vm_patches_raw_qemu_and_returns_the_websocket() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    let session = provider
        .open_vnc(&ExternalId::new("vm"), "de-de")
        .await
        .expect("a session");

    assert_eq!(session.host, "127.0.0.1");
    assert_eq!(session.websocket_path.as_deref(), Some("/"));
    assert_eq!(session.keymap, "de-de");
    assert_eq!(session.password.len(), 8);
    let ports = provider_incus::vnc_ports("leaf-vm");
    assert_eq!(session.port, ports.websocket);

    let recorded = fake.recorded();
    let (method, path, body) = recorded.last().expect("a request");
    assert_eq!(method, "PATCH");
    assert_eq!(path, "/instances/leaf-vm");
    let raw = body
        .as_ref()
        .and_then(|body| body.pointer("/config/raw.qemu"))
        .and_then(serde_json::Value::as_str)
        .expect("raw.qemu is patched");
    assert!(raw.contains("-k de "), "{raw}");
    assert!(
        raw.contains(&format!("websocket=127.0.0.1:{}", ports.websocket)),
        "{raw}"
    );
}
#[tokio::test]
async fn open_vnc_persists_a_generated_password_on_the_instance() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    let session = provider
        .open_vnc(&ExternalId::new("vm"), "en-us")
        .await
        .expect("a session");

    let recorded = fake.recorded();
    let password_patch = recorded.iter().find(|(method, path, body)| {
        method == "PATCH"
            && path == "/instances/leaf-vm"
            && body
                .as_ref()
                .and_then(|body| body.pointer("/config/user.leaf.vnc_password"))
                .and_then(serde_json::Value::as_str)
                == Some(session.password.as_str())
    });
    assert!(
        password_patch.is_some(),
        "the generated VNC password is persisted: {recorded:?}"
    );
}

#[tokio::test]
async fn open_vnc_on_a_running_vm_with_stale_raw_qemu_is_a_conflict() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": {
            "status": "Running",
            "config": { "raw.qemu": "-k en-us" },
        },
    }));
    let provider = provider_with(fake);

    let error = provider
        .open_vnc(&ExternalId::new("vm"), "de-de")
        .await
        .expect_err("needs a restart");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn set_vnc_password_patches_the_instance_config() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    provider
        .set_vnc_password(&ExternalId::new("vm"), "secret12")
        .await
        .expect("password stored");

    let recorded = fake.recorded();
    let (method, path, body) = recorded
        .iter()
        .find(|(method, _, _)| method == "PATCH")
        .expect("a PATCH request");
    assert_eq!(method, "PATCH");
    assert_eq!(path, "/instances/leaf-vm");
    assert_eq!(
        body,
        &Some(serde_json::json!({
            "config": { "user.leaf.vnc_password": "secret12" },
        }))
    );
}

#[tokio::test]
async fn speed_caps_patch_the_incus_network_limits() {
    use agent_core::network::NetworkProvider as _;

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    provider
        .apply_speed_caps(&ExternalId::new("vm"), 100_000, 0)
        .await
        .expect("caps applied");

    let recorded = fake.recorded();
    let (method, path, body) = recorded.last().expect("a request");
    assert_eq!(method, "PATCH");
    assert_eq!(path, "/instances/leaf-vm");
    assert_eq!(
        body,
        &Some(serde_json::json!({
            "config": {
                "limits.network.egress.rate": "100000kbit",
                "limits.network.ingress.rate": null,
            },
        }))
    );
}

#[tokio::test]
async fn rescue_and_firewall_are_explicitly_unsupported_on_incus() {
    use agent_core::network::NetworkProvider as _;

    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    let rescue = provider
        .rescue(&ExternalId::new("vm"), "secret")
        .await
        .expect_err("incus has no rescue image");
    assert!(matches!(rescue, DomainError::Unsupported(_)), "{rescue}");

    let firewall = provider
        .apply_firewall(&ExternalId::new("vm"), &[])
        .await
        .expect_err("incus does not serve instance firewalls");
    assert!(
        matches!(firewall, DomainError::Unsupported(_)),
        "{firewall}"
    );
    assert!(
        fake.recorded().is_empty(),
        "no silent config write: {:?}",
        fake.recorded()
    );
}

#[tokio::test]
async fn hostname_change_execs_in_a_container_and_refuses_a_vm() {
    let container = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Running", "type": "container", "config": {} },
    }));
    let provider = provider_with(container.clone());
    provider
        .set_hostname(&ExternalId::new("c"), "web-1")
        .await
        .expect("container hostname set");
    let recorded = container.recorded();
    let (method, path, body) = recorded.last().expect("a request");
    assert_eq!(method, "POST");
    assert_eq!(path, "/instances/leaf-c/exec");
    let command = body
        .as_ref()
        .and_then(|body| body.get("command"))
        .and_then(serde_json::Value::as_array)
        .expect("an exec command");
    assert_eq!(command[0], "sh");
    assert_eq!(command.last(), Some(&serde_json::json!("web-1")));

    let vm = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Running", "type": "virtual-machine", "config": {} },
    }));
    let provider = provider_with(vm);
    let error = provider
        .set_hostname(&ExternalId::new("v"), "web-2")
        .await
        .expect_err("a VM hostname needs a guest agent");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
}

#[tokio::test]
async fn open_vnc_advertises_the_configured_host() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "config": {} },
    }));
    let provider = provider_with(fake).with_vnc_host("10.0.0.7".to_owned());

    let session = provider
        .open_vnc(&ExternalId::new("vm"), "en-us")
        .await
        .expect("a session");
    assert_eq!(session.host, "10.0.0.7");
}

#[tokio::test]
async fn a_vm_rebuild_with_a_hostname_refuses_before_reinstalling() {
    use agent_core::lifecycle::RebuildRequest;

    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Running", "type": "virtual-machine", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    let error = provider
        .rebuild(
            &ExternalId::new("vm"),
            RebuildRequest {
                template: "ubuntu/24.04".to_owned(),
                root_password: "Long-enough1".to_owned(),
                hostname: Some("web-1".to_owned()),
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect_err("a VM hostname cannot be set from the host");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    let recorded = fake.recorded();
    assert!(
        recorded
            .iter()
            .all(|(method, path, _)| !(method == "POST" && path.ends_with("/rebuild"))),
        "the guest is not reinstalled: {recorded:?}"
    );
}

#[tokio::test]
async fn a_stopped_container_rebuild_starts_it_before_exec() {
    use agent_core::lifecycle::RebuildRequest;

    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "type": "container", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    provider
        .rebuild(
            &ExternalId::new("c"),
            RebuildRequest {
                template: "alpine/3.22".to_owned(),
                root_password: "Long-enough1".to_owned(),
                hostname: Some("web-1".to_owned()),
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the container rebuild completes");

    let recorded = fake.recorded();
    let start = recorded
        .iter()
        .position(|(method, path, _)| method == "PUT" && path == "/instances/leaf-c/state")
        .expect("the container is started");
    let exec = recorded
        .iter()
        .position(|(method, path, _)| method == "POST" && path.ends_with("/exec"))
        .expect("the guest is exec'd");
    assert!(start < exec, "the start precedes exec: {recorded:?}");
}

#[tokio::test]
async fn a_stopped_vm_rebuild_reinstalls_from_the_remote_image_and_starts_it() {
    use agent_core::lifecycle::RebuildRequest;

    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Stopped", "type": "virtual-machine", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    provider
        .rebuild(
            &ExternalId::new("vm"),
            RebuildRequest {
                template: "images:ubuntu/24.04".to_owned(),
                root_password: "Long-enough1".to_owned(),
                hostname: None,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the VM rebuild completes");

    let recorded = fake.recorded();
    let rebuild = recorded
        .iter()
        .position(|(method, path, _)| method == "POST" && path == "/instances/leaf-vm/rebuild")
        .expect("the VM is rebuilt");
    let start = recorded
        .iter()
        .position(|(method, path, body)| {
            method == "PUT"
                && path == "/instances/leaf-vm/state"
                && body
                    .as_ref()
                    .and_then(|body| body.get("action"))
                    .and_then(serde_json::Value::as_str)
                    == Some("start")
        })
        .expect("the VM is started");
    let exec = recorded
        .iter()
        .position(|(method, path, _)| method == "POST" && path == "/instances/leaf-vm/exec")
        .expect("the root password is set");
    assert!(
        rebuild < start,
        "the start follows the rebuild: {recorded:?}"
    );
    assert!(start < exec, "the password follows the start: {recorded:?}");
    let stop = recorded
        .iter()
        .position(|(method, path, body)| {
            method == "PUT"
                && path == "/instances/leaf-vm/state"
                && body
                    .as_ref()
                    .and_then(|body| body.get("action"))
                    .and_then(serde_json::Value::as_str)
                    == Some("stop")
        })
        .expect("the stopped VM is left stopped");
    assert!(exec < stop, "the stop follows the password: {recorded:?}");

    let (_, _, source) = &recorded[rebuild];
    let source = source.as_ref().expect("a rebuild body");
    assert_eq!(source["source"]["alias"], "ubuntu/24.04");
    assert_eq!(source["source"]["protocol"], "simplestreams");
    assert_eq!(
        source["source"]["server"],
        "https://images.linuxcontainers.org"
    );

    let (_, _, body) = &recorded[exec];
    let body = body.as_ref().expect("an exec body");
    assert_eq!(body["command"][0], "sh");
    assert_eq!(body["command"][2], r#"printf '%s\n' "$INPUT" | chpasswd"#);
    assert_eq!(body["environment"]["INPUT"], "root:Long-enough1");
}

#[tokio::test]
async fn a_running_vm_rebuild_stops_it_before_rebuilding() {
    use agent_core::lifecycle::RebuildRequest;

    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": { "status": "Running", "type": "virtual-machine", "config": {} },
    }));
    let provider = provider_with(fake.clone());

    provider
        .rebuild(
            &ExternalId::new("vm"),
            RebuildRequest {
                template: "ubuntu:24.04".to_owned(),
                root_password: "Long-enough1".to_owned(),
                hostname: None,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the VM rebuild completes");

    let recorded = fake.recorded();
    let stop = recorded
        .iter()
        .position(|(method, path, body)| {
            method == "PUT"
                && path == "/instances/leaf-vm/state"
                && body
                    .as_ref()
                    .and_then(|body| body.get("action"))
                    .and_then(serde_json::Value::as_str)
                    == Some("stop")
        })
        .expect("the running VM is stopped");
    let rebuild = recorded
        .iter()
        .position(|(method, path, _)| method == "POST" && path == "/instances/leaf-vm/rebuild")
        .expect("the VM is rebuilt");
    let start = recorded
        .iter()
        .position(|(method, path, body)| {
            method == "PUT"
                && path == "/instances/leaf-vm/state"
                && body
                    .as_ref()
                    .and_then(|body| body.get("action"))
                    .and_then(serde_json::Value::as_str)
                    == Some("start")
        })
        .expect("the VM is started again");
    assert!(
        stop < rebuild,
        "the stop precedes the rebuild: {recorded:?}"
    );
    assert!(
        rebuild < start,
        "the start follows the rebuild: {recorded:?}"
    );

    let (_, _, source) = &recorded[rebuild];
    let source = source.as_ref().expect("a rebuild body");
    assert_eq!(source["source"]["alias"], "24.04");
    assert_eq!(
        source["source"]["server"],
        "https://cloud-images.ubuntu.com/releases"
    );
}

#[tokio::test]
async fn transfer_exports_a_backup_archive_and_imports_it() {
    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());

    let archive = provider
        .export_instance(
            &ExternalId::new("abc"),
            ExportRequest {
                target_node: "node-b".to_owned(),
                allocations: vec!["alloc-1".to_owned()],
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the instance exports");
    assert_eq!(archive, b"archive-bytes");

    provider
        .import_instance(
            &ExternalId::new("abc"),
            ImportRequest {
                source_node: "node-a".to_owned(),
                target_node: "node-b".to_owned(),
                allocations: vec!["alloc-1".to_owned()],
            },
            &archive,
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the archive imports");

    let recorded = fake.recorded();
    assert!(recorded.iter().any(|(method, path, body)| {
        method == "POST"
            && path == "/instances/leaf-abc/backups"
            && body.as_ref().is_some_and(|body| {
                body["instance_only"] == serde_json::json!(true)
                    && body["optimized_storage"] == serde_json::json!(false)
            })
    }));
    assert!(
        recorded
            .iter()
            .any(|(method, path, _)| method == "GET" && path.ends_with("/export")),
        "{recorded:?}"
    );
    assert!(
        recorded.iter().any(|(method, path, _)| method == "DELETE"
            && path.starts_with("/instances/leaf-abc/backups/")),
        "{recorded:?}"
    );
    assert!(
        recorded
            .iter()
            .any(|(method, path, _)| method == "POST" && path == "/instances"),
        "{recorded:?}"
    );
}

#[tokio::test]
async fn configuration_update_applies_every_part_of_the_configuration() {
    let fake = FakeIncus::default().with_instance(serde_json::json!({
        "metadata": {
            "status": "Running",
            "config": {},
            "devices": { "leaf-mount-9": { "type": "disk", "path": "/old" } },
        },
    }));
    let provider = provider_with(fake.clone());
    provider
        .update_config(
            &ExternalId::new("abc"),
            agent_core::lifecycle::InstanceConfiguration {
                cores: 2,
                memory_mb: 2048,
                disk_gb: 20,
                image: "images:alpine/3.22".to_owned(),
                environment: BTreeMap::from([("SERVER_MEMORY".to_owned(), "2048".to_owned())]),
                startup: "java -jar server.jar".to_owned(),
                allocations: vec![agent_core::lifecycle::InstanceAllocation {
                    id: "allocation-1".to_owned(),
                    ip: "10.0.0.5".to_owned(),
                    port: 25565,
                    primary: true,
                }],
                mounts: vec![agent_core::lifecycle::InstanceMount {
                    source: "/srv/data".to_owned(),
                    target: "/data".to_owned(),
                    read_only: true,
                }],
                process_configuration:
                    r#"{"startup":{"done":["Done"]},"stop":{"type":"command","value":"stop"}}"#
                        .to_owned(),
                extras: BTreeMap::new(),
            },
        )
        .await
        .expect("the configuration applies");

    let recorded = fake.recorded();
    let (_, path, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "PATCH" && path == "/instances/leaf-abc")
        .expect("the instance is patched");
    assert_eq!(path, "/instances/leaf-abc");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["config"]["limits.cpu"], "2");
    assert_eq!(body["config"]["limits.memory"], "2048MiB");
    assert_eq!(body["config"]["environment.SERVER_MEMORY"], "2048");
    assert_eq!(body["config"]["user.leaf.image"], "images:alpine/3.22");
    assert_eq!(body["config"]["user.leaf.startup"], "java -jar server.jar");
    assert!(
        body["config"]["user.leaf.process_configuration"]
            .as_str()
            .is_some_and(|value| value.contains("Done"))
    );
    let allocations: serde_json::Value = serde_json::from_str(
        body["config"]["user.leaf.allocations"]
            .as_str()
            .expect("allocations are JSON text"),
    )
    .expect("allocations parse");
    assert_eq!(allocations[0]["port"], 25565);
    assert_eq!(allocations[0]["primary"], true);
    assert_eq!(body["devices"]["root"]["size"], "20GiB");
    assert_eq!(body["devices"]["leaf-mount-0"]["source"], "/srv/data");
    assert_eq!(body["devices"]["leaf-mount-0"]["path"], "/data");
    assert_eq!(body["devices"]["leaf-mount-0"]["readonly"], true);
    assert_eq!(body["devices"]["leaf-mount-9"], serde_json::Value::Null);
}

#[tokio::test]
async fn cancel_transfer_stops_an_active_export_and_discards_its_backup() {
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let fake = FakeIncus {
        export_started: Some(started.clone()),
        export_release: Some(release.clone()),
        ..FakeIncus::default()
    };
    let provider = provider_with(fake.clone());
    let exporting = Clone::clone(&provider);
    let export = tokio::spawn(async move {
        exporting
            .export_instance(
                &ExternalId::new("abc"),
                ExportRequest {
                    target_node: "node-b".to_owned(),
                    allocations: Vec::new(),
                },
                Box::new(RecordingSink::default()),
            )
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
        .await
        .expect("the export reached the backup download");

    provider
        .cancel_transfer(&ExternalId::new("abc"))
        .await
        .expect("the active transfer cancels");
    release.notify_one();
    let result = export.await.expect("the export task joins");
    assert!(
        matches!(result, Err(DomainError::Conflict(_))),
        "the cancelled export reports a conflict: {result:?}"
    );

    let recorded = fake.recorded();
    assert!(
        recorded.iter().any(|(method, path, _)| {
            method == "DELETE" && path.starts_with("/instances/leaf-abc/backups/")
        }),
        "the temporary backup is discarded: {recorded:?}"
    );
    provider
        .cancel_transfer(&ExternalId::new("abc"))
        .await
        .expect("cancelling an idle instance is a no-op");
}

#[tokio::test]
async fn the_backup_contract_holds_over_the_fake_transport() {
    let fake = FakeIncus::default().with_missing_instance("leaf-missing");
    let provider = provider_with(fake);
    run_backup_contract(
        move || {
            let instance: Arc<dyn InstanceProvider> = Arc::new(Clone::clone(&provider));
            let backups: Arc<dyn BackupProvider> = Arc::new(Clone::clone(&provider));
            (instance, backups)
        },
        InstanceKind::Container,
    )
    .await;
}

#[tokio::test]
async fn backups_create_export_restore_and_delete_through_incus() {
    let fake = FakeIncus::default();
    let provider = provider_with(fake.clone());
    let id = ExternalId::new("abc");
    let store = BackupStore::new(STORE_NODE_LOCAL, BTreeMap::new(), "").expect("a store");

    let archive = provider
        .create_backup(
            &id,
            CreateBackupRequest {
                backup_id: "backup-1".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: Vec::new(),
                include_configuration: false,
                configuration: Vec::new(),
                store,
            },
            Box::new(RecordingBackupSink::default()),
        )
        .await
        .expect("the backup is created");
    assert_eq!(archive.status, BackupStatus::Successful);
    assert_eq!(archive.size_bytes, 13);
    assert_eq!(archive.location, "leaf-abc/leaf-backup-backup-1");
    assert_eq!(archive.checksum.len(), 64);

    let stored = BackupStore::new(STORE_NODE_LOCAL, BTreeMap::new(), archive.location.clone())
        .expect("the store location");
    let downloaded = provider
        .download_backup(
            &id,
            DownloadBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: stored.clone(),
            },
        )
        .await
        .expect("the archive downloads");
    assert_eq!(downloaded, b"archive-bytes");

    BackupProvider::restore_backup(
        &provider,
        &id,
        RestoreBackupRequest {
            backup_id: "backup-1".to_owned(),
            store: stored.clone(),
            truncate: true,
        },
    )
    .await
    .expect("the backup restores");

    provider
        .delete_backup(
            &id,
            DeleteBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: stored,
            },
        )
        .await
        .expect("the backup deletes");

    let recorded = fake.recorded();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "POST" && path == "/instances/leaf-abc/backups")
        .expect("the backup is created");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["name"], "leaf-backup-backup-1");
    assert_eq!(body["instance_only"], true);
    assert_eq!(body["optimized_storage"], false);
    assert!(recorded.iter().any(|(method, path, _)| {
        method == "GET" && path == "/instances/leaf-abc/backups/leaf-backup-backup-1/export"
    }));
    assert!(recorded.iter().any(|(method, path, _)| {
        method == "POST"
            && path == "/instances/leaf-abc/backups/leaf-backup-backup-1?action=restore"
    }));
    assert!(recorded.iter().any(|(method, path, _)| {
        method == "DELETE" && path == "/instances/leaf-abc/backups/leaf-backup-backup-1"
    }));
}

const INCUS_OPERATIONS: [CapabilityOperation; 16] = [
    CapabilityOperation::InstanceCreate,
    CapabilityOperation::InstanceDelete,
    CapabilityOperation::InstancePower,
    CapabilityOperation::InstanceStatus,
    CapabilityOperation::InstanceStats,
    CapabilityOperation::Console,
    CapabilityOperation::Vnc,
    CapabilityOperation::Media,
    CapabilityOperation::OsImages,
    CapabilityOperation::Storage,
    CapabilityOperation::Lifecycle,
    CapabilityOperation::Network,
    CapabilityOperation::Exec,
    CapabilityOperation::Files,
    CapabilityOperation::Backups,
    CapabilityOperation::Transfers,
];

const INCUS_UNSUPPORTED: [CapabilityOperation; 5] = [
    CapabilityOperation::Passthrough,
    CapabilityOperation::Firewall,
    CapabilityOperation::DynamicMapping,
    CapabilityOperation::SystemInfo,
    CapabilityOperation::Diagnostics,
];

#[test]
fn incus_declares_only_the_operations_it_serves() {
    let provider = provider();
    let declaration = provider.declaration();

    assert_eq!(
        declaration.kinds(),
        &[InstanceKind::Container, InstanceKind::Vm]
    );
    assert_eq!(declaration.operations(), INCUS_OPERATIONS);
    for operation in INCUS_UNSUPPORTED {
        assert!(!declaration.declares(operation), "{operation:?}");
    }
    let truth_table = [
        (
            agent_core::MediaProvider::supports_media(&provider),
            CapabilityOperation::Media,
        ),
        (
            agent_core::MediaProvider::supports_os_images(&provider),
            CapabilityOperation::OsImages,
        ),
        (
            agent_core::StorageProvider::supports_storage(&provider),
            CapabilityOperation::Storage,
        ),
        (
            agent_core::LifecycleProvider::supports_lifecycle(&provider),
            CapabilityOperation::Lifecycle,
        ),
        (
            agent_core::NetworkProvider::supports_network(&provider),
            CapabilityOperation::Network,
        ),
        (
            agent_core::ConsoleProvider::supports_vnc(&provider),
            CapabilityOperation::Vnc,
        ),
        (
            agent_core::PassthroughProvider::supports_passthrough(&provider),
            CapabilityOperation::Passthrough,
        ),
        (
            agent_core::ExecProvider::supports_exec(&provider),
            CapabilityOperation::Exec,
        ),
        (
            agent_core::FileProvider::supports_files(&provider),
            CapabilityOperation::Files,
        ),
        (
            agent_core::BackupProvider::supports_backups(&provider),
            CapabilityOperation::Backups,
        ),
        (
            agent_core::TransferProvider::supports_transfers(&provider),
            CapabilityOperation::Transfers,
        ),
    ];
    for (supported, operation) in truth_table {
        assert_eq!(declaration.declares(operation), supported, "{operation:?}");
    }
}

#[test]
fn the_incus_declaration_drives_the_capability_snapshot() {
    let provider = Arc::new(provider());
    let declaration = provider.declaration();
    let mut registry = ProviderRegistry::new();
    registry
        .register_declared(provider, declaration)
        .expect("free kinds");
    let snapshot = NodeRuntime::new(Arc::new(registry)).capabilities();

    for kind in [InstanceKind::Vm, InstanceKind::Container] {
        let scope = CapabilityScope::Instance(kind);
        for operation in INCUS_OPERATIONS {
            assert_eq!(
                snapshot.get(scope, operation),
                Some(&CapabilityState::Ready),
                "{kind} {operation:?}"
            );
        }
        for operation in INCUS_UNSUPPORTED {
            assert_eq!(
                snapshot.get(scope, operation),
                Some(&CapabilityState::Unsupported),
                "{kind} {operation:?}"
            );
        }
    }
    let game = CapabilityScope::Instance(InstanceKind::Game);
    for operation in CapabilityOperation::all() {
        assert_eq!(
            snapshot.get(game, operation),
            Some(&CapabilityState::Unsupported),
            "game {operation:?}"
        );
    }
}
