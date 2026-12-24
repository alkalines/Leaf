use pki::{CertificateAuthority, PanelIdentity, PkiError};
use tempfile::TempDir;

#[test]
fn panel_identity_is_generated_owner_only_and_reloads() {
    let dir = TempDir::new().expect("a temporary directory");
    let identity = PanelIdentity::init(dir.path()).expect("a new panel identity");
    let path = dir.path().join(PanelIdentity::FILE);
    assert!(path.exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the private key file is owner-only");
    }

    let loaded = PanelIdentity::load(dir.path()).expect("reloaded identity");
    assert_eq!(
        loaded.public().fingerprint(),
        identity.public().fingerprint()
    );
    assert_eq!(loaded.public(), identity.public());
}

#[test]
fn initializing_twice_does_not_overwrite_the_panel_identity() {
    let dir = TempDir::new().expect("a temporary directory");
    let first = PanelIdentity::init(dir.path()).expect("first identity");
    let before = std::fs::read(dir.path().join(PanelIdentity::FILE)).expect("file");

    let error = PanelIdentity::init(dir.path()).expect_err("no silent overwrite");
    assert!(matches!(error, PkiError::AlreadyExists { .. }), "{error}");
    let after = std::fs::read(dir.path().join(PanelIdentity::FILE)).expect("file");
    assert_eq!(before, after);
    assert_eq!(
        PanelIdentity::load(dir.path())
            .expect("still loads")
            .public()
            .fingerprint(),
        first.public().fingerprint()
    );
}

#[test]
fn an_existing_ca_without_a_panel_identity_is_not_silently_replaced() {
    let dir = TempDir::new().expect("a temporary directory");
    CertificateAuthority::init(dir.path()).expect("the CA");

    let error = PanelIdentity::load_or_init(dir.path()).expect_err("missing identity");
    assert!(matches!(error, PkiError::MissingIdentity { .. }), "{error}");
    assert!(!dir.path().join(PanelIdentity::FILE).exists());
}

#[test]
fn load_or_init_generates_only_in_a_new_directory() {
    let dir = TempDir::new().expect("a temporary directory");
    let first = PanelIdentity::load_or_init(dir.path()).expect("generated");
    let second = PanelIdentity::load_or_init(dir.path()).expect("loaded");
    assert_eq!(first.public(), second.public());
}

#[test]
fn public_identity_never_contains_private_key_material() {
    let dir = TempDir::new().expect("a temporary directory");
    let identity = PanelIdentity::init(dir.path()).expect("identity");
    let public = serde_json::to_string(&identity.public()).expect("public json");
    assert!(public.contains("fingerprint"));
    assert!(!public.contains("signing_ed25519"));
    assert!(!public.contains("signing_ml_dsa"));
    assert!(!public.contains("kem_x25519"));
    assert!(!public.contains("kem_ml_kem_seed"));
    assert!(!format!("{identity:?}").contains("signing_ed25519"));
}

#[test]
fn a_panel_identity_signs_a_node_binding() {
    let dir = TempDir::new().expect("a temporary directory");
    let panel = PanelIdentity::init(dir.path()).expect("panel identity");
    let node = pq_envelope::IdentityKeypair::generate().expect("node identity");
    let binding = panel
        .sign_node_binding("node-1", &node.public(), 1_766_400_000_000)
        .expect("binding");
    pq_envelope::verify_node_binding(&panel.public(), &binding).expect("verified");
}

#[test]
fn a_world_readable_identity_file_is_refused() {
    let dir = TempDir::new().expect("a temporary directory");
    PanelIdentity::init(dir.path()).expect("identity");
    let path = dir.path().join(PanelIdentity::FILE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let error = PanelIdentity::load(dir.path()).expect_err("insecure permissions");
        assert!(
            matches!(error, PkiError::InsecurePermissions { .. }),
            "{error}"
        );
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}
