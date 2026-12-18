//! Integration scenarios for extension discovery, sandboxing, and lifecycle.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use plugin_host::archive::sha256_hex;
use plugin_host::{
    ExtensionArchiveFetcher, ExtensionCategory, ExtensionError, ExtensionHost, ExtensionHttpClient,
    ExtensionId, ExtensionRegistrationHook, ExtensionStatus, ExtensionUpdate,
    ExtensionUpdateSource, FetchedArchive, HostConfig, HostPorts,
};
use semver::Version;
use serde_json::{Value, json};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const OK_WAT: &str = r#"(module (func (export "_start")))"#;

const CRASH_WAT: &str = r#"(module (func (export "_start") unreachable))"#;

const LOOP_WAT: &str = r#"(module (func (export "_start") (loop br 0)))"#;

const ENV_WAT: &str = r#"
(module
  (import "wasi_snapshot_preview1" "environ_sizes_get" (func $sizes (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "environ_get" (func $get (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "_start")
    (drop (call $sizes (i32.const 0) (i32.const 4)))
    (drop (call $get (i32.const 16) (i32.const 1024)))
    (i32.store (i32.const 8192) (i32.const 1024))
    (i32.store (i32.const 8196) (i32.load (i32.const 4)))
    (drop (call $write (i32.const 1) (i32.const 8192) (i32.const 1) (i32.const 8200)))))
"#;

const HTTP_WAT: &str = r#"
(module
  (import "leaf:host" "http_request" (func $http (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "api.example.com")
  (data (i32.const 100) "/ping")
  (func (export "_start")
    (call $exit (call $http (i32.const 0) (i32.const 15) (i32.const 100) (i32.const 5)))))
"#;

const SECRET_WAT: &str = r#"
(module
  (import "leaf:host" "read_secret" (func $secret (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "PANEL_SECRET")
  (func (export "_start")
    (call $exit (call $secret (i32.const 0) (i32.const 12)))))
"#;

const STORAGE_WAT: &str = r#"
(module
  (import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "note.txt")
  (data (i32.const 100) "hello")
  (func (export "_start")
    (drop (call $open (i32.const 3) (i32.const 0) (i32.const 0) (i32.const 8) (i32.const 9) (i64.const 70) (i64.const 0) (i32.const 0) (i32.const 200)))
    (i32.store (i32.const 16) (i32.const 100))
    (i32.store (i32.const 20) (i32.const 5))
    (call $exit (call $write (i32.load (i32.const 200)) (i32.const 16) (i32.const 1) (i32.const 24)))))
"#;

const STDERR_CRASH_WAT: &str = r#"
(module
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 100) "boom")
  (func (export "_start")
    (i32.store (i32.const 16) (i32.const 100))
    (i32.store (i32.const 20) (i32.const 4))
    (drop (call $write (i32.const 2) (i32.const 16) (i32.const 1) (i32.const 24)))
    unreachable))
"#;

fn extension_id(raw: &str) -> ExtensionId {
    ExtensionId::parse(raw).expect("valid extension identifier")
}

fn base_manifest(id: &str) -> Value {
    json!({
        "id": id,
        "name": "Example Extension",
        "author": "Leaf",
        "version": "1.0.0",
        "description": "Example extension for tests",
        "category": "extension",
        "panel_version": ">=0.1.0, <1.0.0",
        "api_version": ">=1.0.0, <2.0.0",
        "panels": ["admin"],
        "load_order": 0
    })
}

fn manifest_with(id: &str, mutate: impl FnOnce(&mut Value)) -> Value {
    let mut manifest = base_manifest(id);
    mutate(&mut manifest);
    manifest
}

fn manifest_bytes(manifest: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(manifest).expect("manifest JSON")
}

fn file_options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}

fn zip_archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer
            .start_file(*name, file_options())
            .expect("start entry");
        writer.write_all(bytes).expect("write entry");
    }
    writer.finish().expect("finish archive").into_inner()
}

fn extension_archive(manifest: &Value, wasm: &[u8]) -> Vec<u8> {
    let manifest = manifest_bytes(manifest);
    zip_archive(&[
        ("manifest.json", manifest.as_slice()),
        ("extension.wasm", wasm),
        ("README.md", b"# Example Extension\n".as_slice()),
    ])
}

fn write_extension_dir(root: &Path, directory: &str, manifest: &Value, files: &[(&str, &[u8])]) {
    let path = root.join(directory);
    fs::create_dir_all(&path).expect("create extension directory");
    fs::write(path.join("manifest.json"), manifest_bytes(manifest)).expect("write manifest");
    for (name, bytes) in files {
        let target = path.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(target, bytes).expect("write extension file");
    }
}

fn install(host: &mut ExtensionHost, manifest: &Value, wasm: &str) -> ExtensionId {
    let id = extension_id(manifest["id"].as_str().expect("manifest id"));
    let archive = extension_archive(manifest, wasm.as_bytes());
    host.import_archive(&archive, None)
        .expect("archive imports");
    id
}

#[derive(Default)]
struct RecordingHttpClient {
    calls: Mutex<Vec<(String, String)>>,
}

impl RecordingHttpClient {
    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().expect("http lock").clone()
    }
}

impl ExtensionHttpClient for RecordingHttpClient {
    fn request(&self, host: &str, path: &str) -> Result<(), ExtensionError> {
        self.calls
            .lock()
            .expect("http lock")
            .push((host.to_owned(), path.to_owned()));
        Ok(())
    }
}

#[derive(Default)]
struct FakeUpdateSource {
    updates: Mutex<BTreeMap<String, ExtensionUpdate>>,
}

impl FakeUpdateSource {
    fn advertise(&self, source: &str, version: &str, archive_url: &str) {
        self.updates.lock().expect("update lock").insert(
            source.to_owned(),
            ExtensionUpdate {
                version: Version::parse(version).expect("valid version"),
                archive_url: archive_url.to_owned(),
                checksum: None,
            },
        );
    }
}

#[async_trait::async_trait]
impl ExtensionUpdateSource for FakeUpdateSource {
    async fn latest_update(&self, source: &str) -> Result<Option<ExtensionUpdate>, ExtensionError> {
        Ok(self
            .updates
            .lock()
            .expect("update lock")
            .get(source)
            .cloned())
    }
}

#[derive(Default)]
struct RecordingRegistrationHook {
    unregistered: Mutex<Vec<ExtensionId>>,
}

impl ExtensionRegistrationHook for RecordingRegistrationHook {
    fn unregister(&self, id: &ExtensionId) {
        self.unregistered
            .lock()
            .expect("hook lock")
            .push(id.clone());
    }
}

#[derive(Default)]
struct FakeArchiveFetcher {
    archives: Mutex<BTreeMap<String, FetchedArchive>>,
}

#[async_trait::async_trait]
impl ExtensionArchiveFetcher for FakeArchiveFetcher {
    async fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError> {
        self.archives
            .lock()
            .expect("fetch lock")
            .get(url)
            .cloned()
            .ok_or_else(|| ExtensionError::Unavailable(format!("no archive for `{url}`")))
    }
}

fn open_host(root: &Path, config: HostConfig, ports: HostPorts) -> ExtensionHost {
    assert_eq!(config.extensions_dir, root);
    ExtensionHost::open(config, ports).expect("host opens")
}

#[test]
fn discovers_valid_extension_with_manifest_fields() {
    let temp = TempDir::new().expect("temp dir");
    write_extension_dir(
        temp.path(),
        "alpha",
        &base_manifest("alpha"),
        &[
            ("extension.wasm", OK_WAT.as_bytes()),
            ("README.md", b"# Alpha\n".as_slice()),
        ],
    );

    let host = open_host(
        temp.path(),
        HostConfig::new(temp.path()),
        HostPorts::default(),
    );
    let list = host.list();

    assert_eq!(list.len(), 1);
    let extension = &list[0];
    assert_eq!(extension.id.as_str(), "alpha");
    assert_eq!(extension.status, ExtensionStatus::Disabled);
    let manifest = extension.manifest.as_ref().expect("manifest parsed");
    assert_eq!(manifest.name, "Example Extension");
    assert_eq!(manifest.author, "Leaf");
    assert_eq!(manifest.version, Version::new(1, 0, 0));
    assert_eq!(manifest.description, "Example extension for tests");
    assert_eq!(extension.category(), Some(ExtensionCategory::Extension));
    assert_eq!(manifest.panels, vec!["admin".to_owned()]);
    assert_eq!(extension.readme.as_deref(), Some("# Alpha\n"));
}

#[test]
fn malformed_manifest_is_reported_without_stopping_discovery() {
    let temp = TempDir::new().expect("temp dir");
    fs::create_dir_all(temp.path().join("broken")).expect("broken dir");
    fs::write(
        temp.path().join("broken").join("manifest.json"),
        b"{ not json",
    )
    .expect("broken manifest");
    write_extension_dir(
        temp.path(),
        "alpha",
        &base_manifest("alpha"),
        &[("extension.wasm", OK_WAT.as_bytes())],
    );

    let host = open_host(
        temp.path(),
        HostConfig::new(temp.path()),
        HostPorts::default(),
    );
    let broken = host.get(&extension_id("broken")).expect("broken entry");
    assert!(matches!(broken.status, ExtensionStatus::Errored { .. }));
    assert!(
        broken
            .status
            .message()
            .expect("message")
            .contains("manifest")
    );
    assert!(host.get(&extension_id("alpha")).is_some());
}

#[test]
fn filters_extensions_by_category() {
    let temp = TempDir::new().expect("temp dir");
    write_extension_dir(
        temp.path(),
        "alpha",
        &base_manifest("alpha"),
        &[("extension.wasm", OK_WAT.as_bytes())],
    );
    let language = manifest_with("lang", |manifest| {
        manifest["category"] = json!("language");
    });
    write_extension_dir(
        temp.path(),
        "lang",
        &language,
        &[("extension.wasm", OK_WAT.as_bytes())],
    );

    let host = open_host(
        temp.path(),
        HostConfig::new(temp.path()),
        HostPorts::default(),
    );
    let extensions = host.list_by_category(ExtensionCategory::Extension);
    let languages = host.list_by_category(ExtensionCategory::Language);

    assert_eq!(extensions.len(), 1);
    assert_eq!(extensions[0].id.as_str(), "alpha");
    assert_eq!(languages.len(), 1);
    assert_eq!(languages[0].id.as_str(), "lang");
}

#[test]
fn import_rejects_identifier_mismatch_with_directory() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_bytes(&base_manifest("right-id"));
    let archive = zip_archive(&[
        ("wrong-id/manifest.json", manifest.as_slice()),
        ("wrong-id/extension.wasm", OK_WAT.as_bytes()),
    ]);

    let error = host
        .import_archive(&archive, None)
        .expect_err("mismatch is rejected");
    assert!(matches!(error, ExtensionError::Validation(_)));
    assert!(!root.join("right-id").exists());
    assert!(!root.join("wrong-id").exists());
}

#[test]
fn import_validates_checksum_and_installs_files() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let archive = extension_archive(&base_manifest("alpha"), OK_WAT.as_bytes());
    let checksum = sha256_hex(&archive);

    let id = host
        .import_archive(&archive, Some(&checksum))
        .expect("valid archive imports");
    let installed = host.get(&id).expect("installed");
    assert_eq!(installed.status, ExtensionStatus::Disabled);
    assert_eq!(installed.readme.as_deref(), Some("# Example Extension\n"));
    assert!(root.join("alpha").join("manifest.json").is_file());
    assert!(root.join("alpha").join("extension.wasm").is_file());

    let bad_archive = extension_archive(&base_manifest("beta"), OK_WAT.as_bytes());
    let error = host
        .import_archive(&bad_archive, Some("deadbeef"))
        .expect_err("checksum mismatch rejects");
    assert!(matches!(error, ExtensionError::ChecksumMismatch));
    assert!(!root.join("beta").exists());
}

#[test]
fn import_rejects_traversal_archive_and_writes_nothing() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_bytes(&base_manifest("alpha"));
    let archive = zip_archive(&[
        ("manifest.json", manifest.as_slice()),
        ("../escape.txt", b"bad".as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ]);

    let error = host
        .import_archive(&archive, None)
        .expect_err("traversal rejects");
    assert!(matches!(error, ExtensionError::Traversal(_)));
    assert!(!temp.path().join("escape.txt").exists());
    assert!(!root.join("alpha").exists());

    let absolute = zip_archive(&[
        ("manifest.json", manifest.as_slice()),
        ("/absolute.txt", b"bad".as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ]);
    let error = host
        .import_archive(&absolute, None)
        .expect_err("absolute path rejects");
    assert!(matches!(error, ExtensionError::Traversal(_)));
}

#[test]
fn failed_replacement_leaves_existing_installation_intact() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("alpha"), OK_WAT);
    let traversal = zip_archive(&[
        ("../escape.txt", b"bad".as_slice()),
        (
            "manifest.json",
            manifest_bytes(&base_manifest("alpha")).as_slice(),
        ),
    ]);

    let error = host
        .import_archive(&traversal, None)
        .expect_err("traversal rejects");
    assert!(matches!(error, ExtensionError::Traversal(_)));
    let installed = host.get(&id).expect("existing installation remains");
    assert_eq!(
        installed.manifest.as_ref().expect("manifest").version,
        Version::new(1, 0, 0)
    );
    assert!(root.join("alpha").join("extension.wasm").is_file());
}

#[test]
fn import_replaces_existing_installation_and_preserves_state() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let v1 = manifest_with("alpha", |manifest| {
        manifest["settings"] =
            json!([{ "key": "greeting", "label": "Greeting", "default": "hello" }]);
    });
    let id = install(&mut host, &v1, OK_WAT);
    host.enable(&id).expect("enable v1");
    host.save_settings(
        &id,
        BTreeMap::from([("greeting".to_owned(), "hi".to_owned())]),
    )
    .expect("save settings");

    let mut v2 = manifest_with("alpha", |manifest| {
        manifest["version"] = json!("2.0.0");
        manifest["settings"] =
            json!([{ "key": "greeting", "label": "Greeting", "default": "hello" }]);
    });
    v2["load_order"] = json!(5);
    let archive = extension_archive(&v2, OK_WAT.as_bytes());
    host.import_archive(&archive, None)
        .expect("replacement imports");

    let replaced = host.get(&id).expect("replaced");
    assert_eq!(
        replaced.manifest.as_ref().expect("manifest").version,
        Version::new(2, 0, 0)
    );
    assert_eq!(
        replaced.settings.get("greeting").map(String::as_str),
        Some("hi")
    );
    assert!(replaced.enabled);
    assert_eq!(replaced.load_order, 0);
}

#[test]
fn crash_is_contained_and_other_extensions_still_load() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let crasher = install(&mut host, &base_manifest("crasher"), CRASH_WAT);
    let steady = install(&mut host, &base_manifest("steady"), OK_WAT);
    host.enable(&crasher).expect("enable crasher");
    host.enable(&steady).expect("enable steady");

    let report = host.start();

    assert_eq!(report.loaded.len(), 1);
    assert_eq!(report.loaded[0].id, steady);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].id, crasher);
    assert!(report.errors[0].crashed);
    assert_ne!(report.errors[0].message, "");
    let crashed_record = host.get(&crasher).expect("crasher record");
    assert!(matches!(
        crashed_record.status,
        ExtensionStatus::Crashed { .. }
    ));
    assert!(!crashed_record.enabled);
    assert_eq!(
        host.get(&steady).expect("steady record").status,
        ExtensionStatus::Enabled
    );

    let second = host.start();
    assert_eq!(second.loaded.len(), 1);
    assert_eq!(second.loaded[0].id, steady);
    assert_eq!(second.errors, vec![]);
}

#[test]
fn infinite_loop_is_stopped_by_fuel_limit() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("looper"), LOOP_WAT);
    host.enable(&id).expect("enable looper");

    let report = host.start();

    assert_eq!(report.loaded.len(), 0);
    assert_eq_error(&report, &id);
    assert!(matches!(
        host.get(&id).expect("record").status,
        ExtensionStatus::Crashed { .. }
    ));
}

fn assert_eq_error(report: &plugin_host::LoadReport, id: &ExtensionId) {
    let error = report
        .errors
        .iter()
        .find(|error| &error.id == id)
        .expect("load error recorded");
    assert!(error.crashed);
    assert!(
        error.message.to_lowercase().contains("fuel"),
        "unexpected message: {}",
        error.message
    );
}

#[test]
fn undeclared_network_capability_is_refused() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let http = Arc::new(RecordingHttpClient::default());
    let ports = HostPorts {
        http_client: http.clone(),
        ..HostPorts::default()
    };
    let mut host = open_host(&root, HostConfig::new(&root), ports);
    let id = install(&mut host, &base_manifest("fetcher"), HTTP_WAT);
    host.enable(&id).expect("enable fetcher");

    let report = host.start();

    assert_eq!(report.loaded.len(), 0);
    let error = &report.errors[0];
    assert!(error.crashed);
    assert!(error.message.contains("network capability"));
    assert_eq!(http.calls(), vec![]);
}

#[test]
fn declared_network_capability_reaches_bridge() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let http = Arc::new(RecordingHttpClient::default());
    let ports = HostPorts {
        http_client: http.clone(),
        ..HostPorts::default()
    };
    let mut host = open_host(&root, HostConfig::new(&root), ports);
    let manifest = manifest_with("fetcher", |manifest| {
        manifest["capabilities"] = json!({ "http": ["api.example.com"] });
    });
    let id = install(&mut host, &manifest, HTTP_WAT);
    host.enable(&id).expect("enable fetcher");

    let report = host.start();

    assert_eq!(report.loaded.len(), 1);
    assert_eq!(report.loaded[0].id, id);
    assert_eq!(
        http.calls(),
        vec![("api.example.com".to_owned(), "/ping".to_owned())]
    );
}

#[test]
fn panel_secrets_are_unreadable() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("snooper"), SECRET_WAT);
    host.enable(&id).expect("enable snooper");

    let report = host.start();

    assert_eq!(report.loaded.len(), 0);
    let error = &report.errors[0];
    assert!(error.crashed);
    assert!(error.message.contains("access denied"));
    assert!(error.message.contains("secrets"));
    assert!(
        !report
            .loaded
            .iter()
            .any(|loaded| loaded.stdout.contains("SECRET"))
    );
}

#[test]
fn storage_capability_grants_private_directory() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_with("writer", |manifest| {
        manifest["capabilities"] = json!({ "storage": true });
    });
    let id = install(&mut host, &manifest, STORAGE_WAT);
    host.enable(&id).expect("enable writer");

    let report = host.start();

    assert_eq!(report.loaded.len(), 1, "errors: {:?}", report.errors);
    let note = fs::read_to_string(root.join("writer").join("storage").join("note.txt"))
        .expect("storage file written");
    assert_eq!(note, "hello");
}

#[test]
fn missing_storage_capability_denies_filesystem_access() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("writer"), STORAGE_WAT);
    host.enable(&id).expect("enable writer");

    let report = host.start();

    assert_eq!(report.loaded.len(), 0);
    assert!(report.errors[0].crashed);
    assert!(
        !root
            .join("writer")
            .join("storage")
            .join("note.txt")
            .exists()
    );
}

#[test]
fn incompatible_extension_is_refused_on_enable() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let api_incompatible = manifest_with("future-api", |manifest| {
        manifest["api_version"] = json!(">=2.0.0");
    });
    let id = install(&mut host, &api_incompatible, OK_WAT);

    let error = host.enable(&id).expect_err("API mismatch refused");
    assert!(matches!(error, ExtensionError::Incompatible(_)));
    assert!(error.to_string().contains("API"));
    let record = host.get(&id).expect("record");
    assert!(matches!(
        record.status,
        ExtensionStatus::Incompatible { .. }
    ));
    assert!(!record.enabled);

    let panel_incompatible = manifest_with("future-panel", |manifest| {
        manifest["panel_version"] = json!(">=9.0.0");
    });
    let other = install(&mut host, &panel_incompatible, OK_WAT);
    let error = host.enable(&other).expect_err("panel mismatch refused");
    assert!(matches!(error, ExtensionError::Incompatible(_)));
    assert!(error.to_string().contains("panel"));
}

#[test]
fn compatible_extension_enables_and_loads() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("alpha"), OK_WAT);

    host.enable(&id).expect("compatible enable");
    assert_eq!(
        host.get(&id).expect("record").status,
        ExtensionStatus::Enabled
    );
    let report = host.start();
    assert_eq!(report.loaded.len(), 1);
    assert_eq!(report.errors, vec![]);
}

#[test]
fn settings_are_saved_and_read_by_the_extension() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_with("greeter", |manifest| {
        manifest["settings"] = json!([
            { "key": "greeting", "label": "Greeting", "default": "hello" }
        ]);
    });
    let id = install(&mut host, &manifest, ENV_WAT);
    host.enable(&id).expect("enable greeter");

    assert_eq!(
        host.settings(&id)
            .expect("settings")
            .get("greeting")
            .map(String::as_str),
        Some("hello")
    );

    let unknown = host.save_settings(
        &id,
        BTreeMap::from([("missing".to_owned(), "x".to_owned())]),
    );
    assert!(matches!(unknown, Err(ExtensionError::Settings(_))));

    host.save_settings(
        &id,
        BTreeMap::from([("greeting".to_owned(), "hi".to_owned())]),
    )
    .expect("save settings");
    let report = host.start();
    assert_eq!(report.loaded.len(), 1);
    assert!(
        report.loaded[0].stdout.contains("LEAF_SETTING_GREETING=hi"),
        "stdout: {:?}",
        report.loaded[0].stdout
    );

    drop(host);
    let reopened = open_host(&root, HostConfig::new(&root), HostPorts::default());
    assert_eq!(
        reopened
            .settings(&id)
            .expect("settings persist")
            .get("greeting")
            .map(String::as_str),
        Some("hi")
    );
}

#[test]
fn safe_mode_loads_nothing_and_keeps_persisted_state() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let id = install(&mut host, &base_manifest("alpha"), OK_WAT);
    host.enable(&id).expect("enable alpha");
    drop(host);

    let mut safe = open_host(
        &root,
        HostConfig::new(&root).with_safe_mode(true),
        HostPorts::default(),
    );
    let listed = safe.get(&id).expect("listed in safe mode");
    assert_eq!(listed.status, ExtensionStatus::Disabled);
    assert!(!listed.enabled);
    let report = safe.start();
    assert_eq!(report.loaded, vec![]);
    assert_eq!(report.errors, vec![]);
    let enable = safe.enable(&id).expect_err("safe mode refuses enable");
    assert!(matches!(enable, ExtensionError::SafeMode));
    assert!(safe.is_safe_mode());
    drop(safe);

    let mut normal = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let report = normal.start();
    assert_eq!(report.loaded.len(), 1);
    assert_eq!(report.loaded[0].id, id);
}

#[test]
fn development_mode_surfaces_guest_stderr() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut dev = open_host(
        &root,
        HostConfig::new(&root).with_development_mode(true),
        HostPorts::default(),
    );
    let id = install(&mut dev, &base_manifest("noisy"), STDERR_CRASH_WAT);
    dev.enable(&id).expect("enable noisy");
    let report = dev.start();
    let error = &report.errors[0];
    assert!(error.crashed);
    assert!(error.message.contains("boom"), "message: {}", error.message);
    assert!(dev.is_development_mode());

    let temp_quiet = TempDir::new().expect("temp dir");
    let quiet_root = temp_quiet.path().join("extensions");
    let mut quiet = open_host(
        &quiet_root,
        HostConfig::new(&quiet_root),
        HostPorts::default(),
    );
    let quiet_id = install(&mut quiet, &base_manifest("noisy"), STDERR_CRASH_WAT);
    quiet.enable(&quiet_id).expect("enable noisy");
    let quiet_report = quiet.start();
    let quiet_error = &quiet_report.errors[0];
    assert!(quiet_error.crashed);
    assert!(!quiet_error.message.contains("boom"));
}

#[test]
fn uninstall_removes_files_state_and_registrations() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let hook = Arc::new(RecordingRegistrationHook::default());
    let ports = HostPorts {
        registration_hook: hook.clone(),
        ..HostPorts::default()
    };
    let mut host = open_host(&root, HostConfig::new(&root), ports);
    let manifest = manifest_with("alpha", |manifest| {
        manifest["capabilities"] = json!({ "storage": true });
        manifest["settings"] = json!([
            { "key": "greeting", "label": "Greeting", "default": "hello" }
        ]);
    });
    let id = install(&mut host, &manifest, OK_WAT);
    host.enable(&id).expect("enable");
    host.save_settings(
        &id,
        BTreeMap::from([("greeting".to_owned(), "hi".to_owned())]),
    )
    .expect("save");
    assert_eq!(host.start().loaded.len(), 1);

    host.uninstall(&id).expect("uninstall");

    assert!(host.get(&id).is_none());
    assert!(host.list().is_empty());
    assert!(!root.join("alpha").exists());
    assert_eq!(
        hook.unregistered.lock().expect("hook lock").as_slice(),
        std::slice::from_ref(&id)
    );
    let missing = host.uninstall(&id).expect_err("second uninstall fails");
    assert!(matches!(missing, ExtensionError::NotFound(_)));

    let reopened = open_host(&root, HostConfig::new(&root), HostPorts::default());
    assert!(reopened.list().is_empty());
}

#[test]
fn load_order_and_reorder_control_start_order() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let first = install(
        &mut host,
        &manifest_with("first", |manifest| manifest["load_order"] = json!(20)),
        OK_WAT,
    );
    let second = install(
        &mut host,
        &manifest_with("second", |manifest| manifest["load_order"] = json!(10)),
        OK_WAT,
    );
    let third = install(
        &mut host,
        &manifest_with("third", |manifest| manifest["load_order"] = json!(10)),
        OK_WAT,
    );
    for id in [&first, &second, &third] {
        host.enable(id).expect("enable");
    }

    let report = host.start();
    let order: Vec<ExtensionId> = report
        .loaded
        .iter()
        .map(|loaded| loaded.id.clone())
        .collect();
    assert_eq!(order, vec![second.clone(), third.clone(), first.clone()]);

    host.reorder(&[first.clone(), third.clone(), second.clone()])
        .expect("reorder");
    let report = host.start();
    let order: Vec<ExtensionId> = report
        .loaded
        .iter()
        .map(|loaded| loaded.id.clone())
        .collect();
    assert_eq!(order, vec![first.clone(), third.clone(), second.clone()]);
    assert_eq!(host.get(&first).expect("first").load_order, 0);
}

#[tokio::test]
async fn update_available_is_reported_and_applied() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let fake_updates = Arc::new(FakeUpdateSource::default());
    let source = "https://updates.example.com/alpha.json";
    fake_updates.advertise(
        source,
        "1.1.0",
        "https://updates.example.com/alpha-1.1.0.zip",
    );
    let ports = HostPorts {
        update_source: fake_updates.clone(),
        ..HostPorts::default()
    };
    let mut host = open_host(&root, HostConfig::new(&root), ports);
    let manifest = manifest_with("alpha", |manifest| {
        manifest["update_source"] = json!(source);
        manifest["settings"] = json!([
            { "key": "greeting", "label": "Greeting", "default": "hello" }
        ]);
    });
    let id = install(&mut host, &manifest, OK_WAT);
    host.enable(&id).expect("enable");
    host.save_settings(
        &id,
        BTreeMap::from([("greeting".to_owned(), "hi".to_owned())]),
    )
    .expect("save");

    let available = host.check_update(&id).await.expect("check update");
    assert_eq!(available, Some(Version::new(1, 1, 0)));
    assert_eq!(
        host.get(&id).expect("record").update_available,
        Some(Version::new(1, 1, 0))
    );

    let newer = manifest_with("alpha", |manifest| {
        manifest["version"] = json!("1.1.0");
        manifest["update_source"] = json!(source);
        manifest["settings"] = json!([
            { "key": "greeting", "label": "Greeting", "default": "hello" }
        ]);
    });
    let archive = extension_archive(&newer, OK_WAT.as_bytes());
    host.update(&id, &archive, None).expect("apply update");

    let updated_record = host.get(&id).expect("updated record");
    assert_eq!(
        updated_record.manifest.as_ref().expect("manifest").version,
        Version::new(1, 1, 0)
    );
    assert!(updated_record.update_available.is_none());
    assert!(updated_record.enabled);
    assert_eq!(
        updated_record.settings.get("greeting").map(String::as_str),
        Some("hi")
    );

    let same = host
        .update(&id, &archive, None)
        .expect_err("same version is not an update");
    assert!(matches!(same, ExtensionError::Validation(_)));
}

#[tokio::test]
async fn import_from_url_installs_fetched_archive() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let archive = extension_archive(&base_manifest("alpha"), OK_WAT.as_bytes());
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    fetcher.archives.lock().expect("fetch lock").insert(
        "https://extensions.example.com/alpha.zip".to_owned(),
        FetchedArchive {
            bytes: archive.clone(),
            checksum: Some(sha256_hex(&archive)),
        },
    );
    let ports = HostPorts {
        archive_fetcher: fetcher,
        ..HostPorts::default()
    };
    let mut host = open_host(&root, HostConfig::new(&root), ports);

    let id = host
        .import_from_url("https://extensions.example.com/alpha.zip")
        .await
        .expect("URL import");
    assert_eq!(id.as_str(), "alpha");
    assert!(host.get(&id).is_some());
}

#[test]
fn reserved_identifier_is_rejected() {
    assert!(ExtensionId::parse("panel").is_err());
    assert!(ExtensionId::parse("Upper").is_err());
    assert!(ExtensionId::parse("bad_slug").is_err());
    assert_eq!(extension_id("good-slug").as_str(), "good-slug");
}

#[test]
fn settings_form_shows_defaults_and_saved_values() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_with("greeter", |manifest| {
        manifest["settings"] = json!([
            { "key": "greeting", "label": "Greeting", "default": "hello" },
            { "key": "shout", "label": "Shout", "default": "no" },
            { "key": "note", "label": "Note" }
        ]);
    });
    let id = install(&mut host, &manifest, ENV_WAT);
    host.enable(&id).expect("enable greeter");

    let form = host.settings_form(&id).expect("form");
    assert_eq!(form.extension, "greeter");
    assert_eq!(form.fields.len(), 3);
    assert_eq!(form.fields[0].key, "greeting");
    assert_eq!(form.fields[0].label, "Greeting");
    assert_eq!(form.fields[0].default.as_deref(), Some("hello"));
    assert_eq!(form.fields[0].value, "hello");
    assert_eq!(form.fields[2].default, None);
    assert_eq!(form.fields[2].value, "");

    host.save_settings(
        &id,
        BTreeMap::from([("greeting".to_owned(), "hi".to_owned())]),
    )
    .expect("save settings");
    let saved = host.settings_form(&id).expect("form");
    assert_eq!(saved.fields[0].value, "hi");
    assert_eq!(saved.fields[1].value, "no");

    host.save_settings(
        &id,
        BTreeMap::from([
            ("greeting".to_owned(), "welcome".to_owned()),
            ("shout".to_owned(), "yes".to_owned()),
        ]),
    )
    .expect("save both settings");
    let report = host.start();
    assert_eq!(report.loaded.len(), 1);
    assert!(
        report.loaded[0]
            .stdout
            .contains("LEAF_SETTING_GREETING=welcome")
    );
    assert!(report.loaded[0].stdout.contains("LEAF_SETTING_SHOUT=yes"));
}

#[test]
fn errored_extension_is_reported_and_others_still_load() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let broken = install(&mut host, &base_manifest("broken"), OK_WAT);
    let steady = install(&mut host, &base_manifest("steady"), OK_WAT);
    host.enable(&broken).expect("enable broken");
    host.enable(&steady).expect("enable steady");
    fs::remove_file(root.join("broken").join("extension.wasm")).expect("remove entrypoint");

    let report = host.start();

    assert_eq!(report.loaded.len(), 1);
    assert_eq!(report.loaded[0].id, steady);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].id, broken);
    assert!(!report.errors[0].crashed);
    assert_ne!(report.errors[0].message, "");
    let record = host.get(&broken).expect("broken record");
    assert!(matches!(record.status, ExtensionStatus::Errored { .. }));
    assert!(!record.enabled);
    assert_eq!(
        host.get(&steady).expect("steady record").status,
        ExtensionStatus::Enabled
    );
}

#[test]
fn task_and_background_invocations_reach_the_sandbox() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path().join("extensions");
    let mut host = open_host(&root, HostConfig::new(&root), HostPorts::default());
    let manifest = manifest_with("audit", |manifest| {
        manifest["capabilities"] = json!({
            "task_types": true,
            "background_tasks": true
        });
        manifest["extension_points"] = json!({
            "task_types": [{"action": "audit_flush", "permission": "startup.update"}],
            "background_tasks": [{"name": "audit_prune", "interval_seconds": 60}]
        });
    });
    let id = install(&mut host, &manifest, ENV_WAT);

    assert!(matches!(
        host.execute_task(&id, "audit_flush", "now"),
        Err(ExtensionError::Validation(_))
    ));

    host.enable(&id).expect("enable audit");
    let report = host.start();
    assert_eq!(report.loaded.len(), 1);

    let task = host
        .execute_task(&id, "audit_flush", "now")
        .expect("the task runs");
    assert!(
        task.stdout.contains("LEAF_TASK_ACTION=audit_flush"),
        "stdout: {:?}",
        task.stdout
    );
    assert!(
        task.stdout.contains("LEAF_TASK_PAYLOAD=now"),
        "stdout: {:?}",
        task.stdout
    );

    let background = host
        .execute_background_task(&id, "audit_prune")
        .expect("the background task runs");
    assert!(
        background
            .stdout
            .contains("LEAF_BACKGROUND_TASK=audit_prune"),
        "stdout: {:?}",
        background.stdout
    );

    let missing = extension_id("missing");
    assert!(matches!(
        host.execute_task(&missing, "audit_flush", "now"),
        Err(ExtensionError::NotFound(_))
    ));
}
