//! The host adapter's update installer, rollback, and extension preflight.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use domain_extensions::ExtensionCompatibility;
use domain_platform::PanelHost;
use leaf_kernel::error::DomainError;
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

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("leaf-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut permissions = std::fs::metadata(path)
        .expect("script metadata")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).expect("script executable");
}

fn fake_updater(root: &Path, fail: bool) -> PathBuf {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).expect("bin directory");
    let script = bin.join("leaf-updater");
    let log = root.join("updater.log");
    let body = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"$*\" >> '{log}'\n\
         if [ \"$1\" = \"apply\" ]; then\n\
           if [ '{fail}' = \"true\" ]; then\n\
             printf '%s\\n' 'replacement failed' >&2\n\
             exit 1\n\
           fi\n\
           mkdir -p \"$9\"\n\
           printf '%s\\n' \"$3\" > \"$9/version\"\n\
           cp \"$5\" \"$9/package\"\n\
         elif [ \"$1\" = \"rollback\" ]; then\n\
           mkdir -p \"$5\"\n\
           printf '%s\\n' \"$3\" > \"$5/version\"\n\
         fi\n",
        log = log.display(),
        fail = if fail { "true" } else { "false" },
    );
    std::fs::write(&script, body).expect("write updater script");
    #[cfg(unix)]
    make_executable(&script);
    script
}

fn host(root: &Path, fail: bool) -> SystemPanelHost {
    SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_updates_dir(root.join("updates").to_string_lossy())
        .with_install_dir(root.join("install").to_string_lossy())
        .with_updater_program(fake_updater(root, fail).to_string_lossy())
}

#[test]
fn apply_update_stages_the_package_and_replaces_the_installation_through_the_updater() {
    let root = temp_root("update-apply");
    let host = host(&root, false);
    let payload = package(&[("bin/leaf-api", b"new-binary"), ("share/version", b"0.2.0")]);

    host.apply_update("0.2.0", &payload).expect("applied");

    let updates = root.join("updates");
    assert_eq!(
        std::fs::read(updates.join("0.2.0.pkg")).expect("package staged"),
        payload
    );
    assert_eq!(
        std::fs::read(updates.join("0.2.0/bin/leaf-api")).expect("binary unpacked"),
        b"new-binary"
    );
    assert_eq!(
        std::fs::read(updates.join("0.2.0/share/version")).expect("metadata unpacked"),
        b"0.2.0"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("install/version")).expect("install version"),
        "0.2.0\n"
    );
    assert_eq!(
        std::fs::read(root.join("install/package")).expect("install package"),
        payload
    );
    let log = std::fs::read_to_string(root.join("updater.log")).expect("updater log");
    assert!(log.contains("apply --version 0.2.0"), "{log}");
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn apply_update_fails_and_reports_no_new_version_when_the_updater_refuses() {
    let root = temp_root("update-apply-fail");
    let host = host(&root, true);
    let payload = package(&[("bin/leaf-api", b"new-binary")]);

    let failed = host.apply_update("0.2.0", &payload);

    assert!(failed.is_err());
    assert!(
        failed
            .expect_err("the updater failure propagates")
            .to_string()
            .contains("replacement failed")
    );
    assert!(!root.join("install/version").exists());
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn rollback_runs_the_updater_and_restores_the_previous_installation() {
    let root = temp_root("update-rollback");
    let host = host(&root, false);
    std::fs::create_dir_all(root.join("install")).expect("install directory");
    std::fs::write(root.join("install/version"), "0.1.0\n").expect("previous version");
    let payload = package(&[("bin/leaf-api", b"new-binary")]);
    host.apply_update("0.2.0", &payload).expect("applied");
    assert_eq!(
        std::fs::read_to_string(root.join("install/version")).expect("new version"),
        "0.2.0\n"
    );

    host.rollback("0.1.0").expect("rolled back");

    assert_eq!(
        std::fs::read_to_string(root.join("install/version")).expect("restored version"),
        "0.1.0\n"
    );
    assert!(!root.join("updates/0.2.0.pkg").exists());
    assert!(!root.join("updates/0.2.0").exists());
    let log = std::fs::read_to_string(root.join("updater.log")).expect("updater log");
    assert!(log.contains("rollback --version 0.1.0"), "{log}");
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn apply_update_refuses_a_version_that_escapes_the_update_directory() {
    let root = temp_root("update-escape");
    let host = host(&root, false);
    let payload = package(&[("bin/leaf-api", b"new-binary")]);

    let refused = host.apply_update("../evil", &payload);

    assert!(refused.is_err());
    assert!(!root.join("updates").exists());
    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn store_update_backup_writes_the_dump_next_to_the_package() {
    let root = temp_root("update-backup");
    let host = host(&root, false);

    host.store_update_backup("0.2.0", b"database-dump")
        .expect("stored");

    assert_eq!(
        std::fs::read(root.join("updates/0.2.0.backup")).expect("backup written"),
        b"database-dump"
    );
    std::fs::remove_dir_all(&root).expect("cleanup");
}

struct FakeCompatibility(Vec<String>);

impl ExtensionCompatibility for FakeCompatibility {
    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError> {
        assert_eq!(target_version, "0.2.0");
        Ok(self.0.clone())
    }
}

#[test]
fn incompatible_enabled_extensions_come_from_the_loaded_extension_host() {
    let host = SystemPanelHost::new("0.1.0", vec!["leaf-api".to_owned()])
        .with_extension_compatibility(Arc::new(FakeCompatibility(vec!["backup-plus".to_owned()])));

    assert_eq!(
        host.incompatible_enabled_extensions("0.2.0")
            .expect("checked"),
        vec!["backup-plus".to_owned()]
    );
}
