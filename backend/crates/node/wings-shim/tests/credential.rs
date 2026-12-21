//! Node-local shim credentials: validation, private storage, and rotation.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use agent_core::state::InstanceState;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use wings_shim::{
    CredentialError, Credentials, InstallScript, NodeLocalCredential, ServerRecord, Shim,
};

const NODE: &str = "node-1";
const SECRET: &str = "node-local-credential-0123456789abcdef";
const UUID: &str = "6a1c1f1e-0000-4000-8000-0000000000b1";

fn file_mode(path: &Path) -> u32 {
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

fn shim_with_server(credentials: Credentials) -> Shim {
    let shim = Shim::new(credentials);
    shim.put(ServerRecord {
        uuid: UUID.to_owned(),
        settings: serde_json::json!({ "image": "images:alpine/3.22" }),
        process_configuration: serde_json::json!({ "startup": { "command": "sh" } }),
        install: InstallScript {
            container_image: "ghcr.io/pelican/installers:alpine".to_owned(),
            entrypoint: "ash".to_owned(),
            script: "echo installing".to_owned(),
        },
        state: InstanceState::Stopped,
    });
    shim
}

async fn boot_list_status(app: &axum::Router, authorization: &str) -> StatusCode {
    let request = Request::builder()
        .method("GET")
        .uri("/api/remote/servers?page=0&per_page=50")
        .header("authorization", authorization)
        .body(Body::empty())
        .expect("a valid request");
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
        .status()
}

#[test]
fn node_local_credentials_are_validated_and_refuse_panel_prefixes() {
    assert!(matches!(
        NodeLocalCredential::new("leafnode_read_0123456789abcdef"),
        Err(CredentialError::PanelPrefix)
    ));
    assert!(matches!(
        NodeLocalCredential::new("leafenroll_0123456789abcdef"),
        Err(CredentialError::PanelPrefix)
    ));
    assert!(matches!(
        NodeLocalCredential::new("too-short"),
        Err(CredentialError::Length)
    ));
    assert!(NodeLocalCredential::new(SECRET).is_ok());
    assert!(matches!(
        Credentials::new(NODE, "leafnode_read_0123456789abcdef"),
        Err(CredentialError::PanelPrefix)
    ));
}

#[test]
fn a_credential_refuses_to_match_the_panel_node_credential() {
    let credential = NodeLocalCredential::new(SECRET).expect("a valid credential");

    assert!(
        credential
            .reject_panel_values(&["panel-credential-0123456789abcdef"])
            .is_ok()
    );
    assert!(matches!(
        credential.reject_panel_values(&[SECRET]),
        Err(CredentialError::PanelValue)
    ));
}

#[test]
fn debug_output_redacts_the_credential() {
    let credential = NodeLocalCredential::new(SECRET).expect("a valid credential");
    let rendered = format!("{credential:?}");

    assert!(!rendered.contains(SECRET), "{rendered}");
    assert!(rendered.contains("redacted"), "{rendered}");
}

#[test]
fn the_credential_file_is_private_and_round_trips() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("wings-credential");

    let generated = NodeLocalCredential::load_or_generate(&path).expect("generated");
    assert_eq!(file_mode(&path), 0o600);
    assert_ne!(generated.expose_secret(), SECRET);
    let loaded = NodeLocalCredential::load_or_generate(&path).expect("loaded");
    assert_eq!(loaded, generated);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    assert!(matches!(
        NodeLocalCredential::load_or_generate(&path),
        Err(CredentialError::InsecurePermissions(_))
    ));
}

#[test]
fn rotation_replaces_the_file_with_a_new_secret() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("wings-credential");
    let first = NodeLocalCredential::load_or_generate(&path).expect("generated");

    let second = NodeLocalCredential::rotate(&path).expect("rotated");

    assert_ne!(first.expose_secret(), second.expose_secret());
    assert_eq!(file_mode(&path), 0o600);
    assert_eq!(
        NodeLocalCredential::load_or_generate(&path).expect("loaded"),
        second
    );
}

#[tokio::test]
async fn rotating_the_shim_credential_refuses_the_old_token() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("wings-credential");
    let first = NodeLocalCredential::load_or_generate(&path).expect("generated");
    let old_header = format!("Bearer {NODE}.{}", first.expose_secret());
    let shim = shim_with_server(Credentials::node_local(NODE, first).expect("credentials"));
    let app = shim.clone().router();
    assert_eq!(boot_list_status(&app, &old_header).await, StatusCode::OK);

    let second = NodeLocalCredential::rotate(&path).expect("rotated");
    let new_header = format!("Bearer {NODE}.{}", second.expose_secret());
    shim.rotate_credential(second)
        .expect("the shim accepts the rotated credential");

    assert_eq!(
        boot_list_status(&app, &old_header).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(boot_list_status(&app, &new_header).await, StatusCode::OK);
}
