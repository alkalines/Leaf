//! The host adapter's update installer.

use std::io::Write as _;

use domain_platform::PanelHost;
use panel_adapters::SystemPanelHost;

fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, path, *content)
            .expect("append");
    }
    let archive = builder.into_inner().expect("finish");
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&archive).expect("gzip");
    encoder.finish().expect("finish")
}

#[test]
fn apply_update_stages_and_unpacks_the_package_into_its_version_directory() {
    let root = std::env::temp_dir().join(format!("leaf-update-{}", std::process::id()));
    let host = SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_updates_dir(root.to_string_lossy());
    let payload = package(&[("bin/leaf-api", b"new-binary"), ("share/version", b"0.2.0")]);

    host.apply_update("0.2.0", &payload).expect("applied");

    assert_eq!(
        std::fs::read(root.join("0.2.0.pkg")).expect("package staged"),
        payload
    );
    assert_eq!(
        std::fs::read(root.join("0.2.0/bin/leaf-api")).expect("binary unpacked"),
        b"new-binary"
    );
    assert_eq!(
        std::fs::read(root.join("0.2.0/share/version")).expect("metadata unpacked"),
        b"0.2.0"
    );
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn apply_update_refuses_a_version_that_escapes_the_update_directory() {
    let root = std::env::temp_dir().join(format!("leaf-update-{}", std::process::id()));
    let host = SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_updates_dir(root.to_string_lossy());
    let payload = package(&[("bin/leaf-api", b"new-binary")]);

    let refused = host.apply_update("../evil", &payload);

    assert!(refused.is_err());
    assert!(!root.exists());
}

#[test]
fn store_update_backup_writes_the_dump_next_to_the_package() {
    let root = std::env::temp_dir().join(format!("leaf-update-backup-{}", std::process::id()));
    let host = SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_updates_dir(root.to_string_lossy());

    host.store_update_backup("0.2.0", b"database-dump")
        .expect("stored");

    assert_eq!(
        std::fs::read(root.join("0.2.0.backup")).expect("backup written"),
        b"database-dump"
    );
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn rollback_removes_the_staged_package_and_directory() {
    let root = std::env::temp_dir().join(format!("leaf-update-rollback-{}", std::process::id()));
    let host = SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_updates_dir(root.to_string_lossy());
    let payload = package(&[("bin/leaf-api", b"new-binary")]);
    host.apply_update("0.2.0", &payload).expect("applied");

    host.rollback("0.2.0").expect("rolled back");

    assert!(!root.join("0.2.0.pkg").exists());
    assert!(!root.join("0.2.0").exists());
    std::fs::remove_dir_all(&root).expect("cleanup");
}
