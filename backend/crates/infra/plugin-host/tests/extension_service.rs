//! Adapter tests: the host port publishes contributions and reconfigures.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain_extensions::{ExtensionCompatibility, ExtensionHostPort, ExtensionPointRegistry};
use leaf_kernel::error::DomainError;
use plugin_host::archive::sha256_hex;
use plugin_host::{
    ExtensionArchiveFetcher, ExtensionError, ExtensionHostAdapter, ExtensionUpdate,
    ExtensionUpdateSource, FetchedArchive, HostConfig, HostPorts,
};
use semver::Version;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const OK_WAT: &str = r#"(module (func (export "_start")))"#;

fn archive() -> Vec<u8> {
    let manifest = serde_json::json!({
        "id": "audit",
        "name": "Audit",
        "author": "Leaf",
        "version": "1.0.0",
        "description": "Audit extension",
        "category": "extension",
        "panel_version": ">=0.1.0",
        "api_version": "^1.0.0",
        "capabilities": {"permissions": true, "render_hooks": true},
        "extension_points": {
            "permissions": [
                {"name": "audit view", "description": "Read audit", "scope": "role"}
            ],
            "render_hooks": [{"position": "footer_start", "content": "<p>hi</p>"}]
        }
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).expect("manifest JSON");
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, bytes) in [
        ("manifest.json", manifest_bytes.as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ] {
        writer.start_file(path, options).expect("starts entry");
        writer.write_all(bytes).expect("writes entry");
    }
    writer.finish().expect("finishes archive").into_inner()
}

fn versioned_archive(id: &str, version: &str, update_source: Option<&str>) -> Vec<u8> {
    let mut manifest = serde_json::json!({
        "id": id,
        "name": "Audit",
        "author": "Leaf",
        "version": version,
        "description": "Audit extension",
        "category": "extension",
        "panel_version": ">=0.1.0",
        "api_version": "^1.0.0"
    });
    if let Some(source) = update_source {
        manifest["update_source"] = serde_json::json!(source);
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).expect("manifest JSON");
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, bytes) in [
        ("manifest.json", manifest_bytes.as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ] {
        writer.start_file(path, options).expect("starts entry");
        writer.write_all(bytes).expect("writes entry");
    }
    writer.finish().expect("finishes archive").into_inner()
}

fn panel_constrained_archive(id: &str, panel_version: &str) -> Vec<u8> {
    let manifest = serde_json::json!({
        "id": id,
        "name": "Audit",
        "author": "Leaf",
        "version": "1.0.0",
        "description": "Audit extension",
        "category": "extension",
        "panel_version": panel_version,
        "api_version": "^1.0.0"
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).expect("manifest JSON");
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, bytes) in [
        ("manifest.json", manifest_bytes.as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ] {
        writer.start_file(path, options).expect("starts entry");
        writer.write_all(bytes).expect("writes entry");
    }
    writer.finish().expect("finishes archive").into_inner()
}

#[derive(Default)]
struct FakeUpdateSource {
    updates: Mutex<BTreeMap<String, ExtensionUpdate>>,
    failures: Mutex<BTreeMap<String, String>>,
}

impl FakeUpdateSource {
    fn advertise(&self, source: &str, version: &str, archive_url: &str, checksum: Option<&str>) {
        self.updates.lock().expect("lock").insert(
            source.to_owned(),
            ExtensionUpdate {
                version: Version::parse(version).expect("version"),
                archive_url: archive_url.to_owned(),
                checksum: checksum.map(ToOwned::to_owned),
            },
        );
    }

    fn fail(&self, source: &str, message: &str) {
        self.failures
            .lock()
            .expect("lock")
            .insert(source.to_owned(), message.to_owned());
    }
}

#[async_trait]
impl ExtensionUpdateSource for FakeUpdateSource {
    async fn latest_update(&self, source: &str) -> Result<Option<ExtensionUpdate>, ExtensionError> {
        if let Some(message) = self.failures.lock().expect("lock").get(source).cloned() {
            return Err(ExtensionError::Unavailable(message));
        }
        Ok(self.updates.lock().expect("lock").get(source).cloned())
    }
}

#[derive(Default)]
struct FakeArchiveFetcher {
    archives: Mutex<BTreeMap<String, FetchedArchive>>,
    requested: Mutex<Vec<String>>,
}

impl FakeArchiveFetcher {
    fn serve(&self, url: &str, bytes: Vec<u8>, checksum: Option<String>) {
        self.archives
            .lock()
            .expect("lock")
            .insert(url.to_owned(), FetchedArchive { bytes, checksum });
    }
}

#[async_trait]
impl ExtensionArchiveFetcher for FakeArchiveFetcher {
    async fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError> {
        self.requested.lock().expect("lock").push(url.to_owned());
        self.archives
            .lock()
            .expect("lock")
            .get(url)
            .cloned()
            .ok_or_else(|| ExtensionError::Unavailable(format!("no archive for `{url}`")))
    }
}

#[test]
fn safe_mode_unloads_and_reloads_enabled_extensions() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(ExtensionPointRegistry::new());
    let adapter = ExtensionHostAdapter::open(HostConfig::new(temp.path()), Arc::clone(&registry))
        .expect("host opens");

    adapter.import_archive(archive(), None).expect("imports");
    adapter.enable("audit").expect("enables");
    assert!(registry.contains("audit"));

    adapter
        .apply_settings(true, false, 1024 * 1024)
        .expect("safe mode on");
    assert!(!registry.contains("audit"));
    let listed = adapter.list(None).expect("lists");
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].enabled);

    adapter
        .apply_settings(false, false, 1024 * 1024)
        .expect("safe mode off");
    assert!(registry.contains("audit"));
    let listed = adapter.list(None).expect("lists");
    assert!(listed[0].enabled);
}

fn update_ports(updates: Arc<FakeUpdateSource>, fetcher: Arc<FakeArchiveFetcher>) -> HostPorts {
    HostPorts {
        update_source: updates,
        archive_fetcher: fetcher,
        ..HostPorts::default()
    }
}

#[tokio::test]
async fn check_updates_reports_updates_and_skips_failing_sources() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(ExtensionPointRegistry::new());
    let source = "https://updates.example.test/audit.json";
    let broken = "https://updates.example.test/broken.json";
    let updates = Arc::new(FakeUpdateSource::default());
    updates.advertise(
        source,
        "1.1.0",
        "https://updates.example.test/audit-1.1.0.zip",
        None,
    );
    updates.fail(broken, "connection refused");
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    let adapter = ExtensionHostAdapter::open_with_ports(
        HostConfig::new(temp.path()),
        update_ports(Arc::clone(&updates), fetcher),
        Arc::clone(&registry),
    )
    .expect("host opens");
    adapter
        .import_archive(versioned_archive("audit", "1.0.0", Some(source)), None)
        .expect("imports audit");
    adapter
        .import_archive(versioned_archive("broken", "1.0.0", Some(broken)), None)
        .expect("imports broken");

    let listed = adapter.check_updates().await.expect("checks updates");
    let audit = listed
        .iter()
        .find(|extension| extension.id == "audit")
        .expect("audit listed");
    assert_eq!(audit.update_available, Some(Version::new(1, 1, 0)));
    let broken = listed
        .iter()
        .find(|extension| extension.id == "broken")
        .expect("broken listed");
    assert_eq!(broken.update_available, None);

    let checked = adapter.check_update("audit").await.expect("checks one");
    assert_eq!(checked.update_available, Some(Version::new(1, 1, 0)));

    let error = adapter
        .check_update("broken")
        .await
        .expect_err("failure propagates");
    assert!(matches!(error, DomainError::Unavailable(_)));
}

#[tokio::test]
async fn update_from_source_downloads_the_advertised_archive() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(ExtensionPointRegistry::new());
    let source = "https://updates.example.test/audit.json";
    let archive_url = "https://updates.example.test/audit-1.1.0.zip";
    let newer = versioned_archive("audit", "1.1.0", Some(source));
    let checksum = format!("sha256:{}", sha256_hex(&newer));
    let updates = Arc::new(FakeUpdateSource::default());
    updates.advertise(source, "1.1.0", archive_url, Some(&checksum));
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    fetcher.serve(archive_url, newer, None);
    let adapter = ExtensionHostAdapter::open_with_ports(
        HostConfig::new(temp.path()),
        update_ports(Arc::clone(&updates), Arc::clone(&fetcher)),
        Arc::clone(&registry),
    )
    .expect("host opens");
    adapter
        .import_archive(versioned_archive("audit", "1.0.0", Some(source)), None)
        .expect("imports");
    adapter.enable("audit").expect("enables");

    let applied = adapter.update_from_source("audit").await.expect("updates");
    assert_eq!(
        applied.manifest.as_ref().expect("manifest").version,
        Version::new(1, 1, 0)
    );
    assert!(applied.update_available.is_none());
    assert!(applied.enabled);
    assert_eq!(
        fetcher.requested.lock().expect("lock").as_slice(),
        [archive_url.to_owned()]
    );
}

#[tokio::test]
async fn update_from_source_rejects_bad_checksum_and_missing_source() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(ExtensionPointRegistry::new());
    let source = "https://updates.example.test/audit.json";
    let archive_url = "https://updates.example.test/audit-1.1.0.zip";
    let newer = versioned_archive("audit", "1.1.0", Some(source));
    let updates = Arc::new(FakeUpdateSource::default());
    updates.advertise(source, "1.1.0", archive_url, Some("sha256:deadbeef"));
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    fetcher.serve(archive_url, newer, None);
    let adapter = ExtensionHostAdapter::open_with_ports(
        HostConfig::new(temp.path()),
        update_ports(Arc::clone(&updates), fetcher),
        Arc::clone(&registry),
    )
    .expect("host opens");
    adapter
        .import_archive(versioned_archive("audit", "1.0.0", Some(source)), None)
        .expect("imports");

    let error = adapter
        .update_from_source("audit")
        .await
        .expect_err("checksum mismatch rejected");
    assert!(matches!(error, DomainError::Validation { .. }));
    assert_eq!(
        adapter
            .get("audit")
            .expect("installed")
            .manifest
            .expect("manifest")
            .version,
        Version::new(1, 0, 0)
    );

    adapter
        .import_archive(versioned_archive("plain", "1.0.0", None), None)
        .expect("imports plain");
    let error = adapter
        .update_from_source("plain")
        .await
        .expect_err("no update source");
    assert!(matches!(error, DomainError::Validation { .. }));
}

#[test]
fn incompatible_enabled_extensions_names_enabled_extensions_excluded_by_the_target() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(ExtensionPointRegistry::new());
    let config =
        HostConfig::new(temp.path()).with_versions(Version::new(0, 1, 0), Version::new(1, 0, 0));
    let adapter = ExtensionHostAdapter::open(config, Arc::clone(&registry)).expect("host opens");
    adapter
        .import_archive(panel_constrained_archive("audit", ">=0.1.0, <0.2.0"), None)
        .expect("imports audit");
    adapter.enable("audit").expect("enables audit");
    adapter
        .import_archive(
            panel_constrained_archive("disabled", ">=0.1.0, <0.2.0"),
            None,
        )
        .expect("imports disabled");

    assert_eq!(
        adapter
            .incompatible_enabled_extensions("0.2.0")
            .expect("checked"),
        vec!["audit".to_owned()]
    );
    assert_eq!(
        adapter
            .incompatible_enabled_extensions("0.1.0")
            .expect("checked"),
        Vec::<String>::new()
    );
    assert!(matches!(
        adapter.incompatible_enabled_extensions("not-a-version"),
        Err(DomainError::Validation { .. })
    ));
}
