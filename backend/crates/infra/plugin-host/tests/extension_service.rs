//! Adapter tests: the host port publishes contributions and reconfigures.

use std::io::Write as _;
use std::sync::Arc;

use domain_extensions::{ExtensionHostPort, ExtensionPointRegistry};
use plugin_host::{ExtensionHostAdapter, HostConfig};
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
