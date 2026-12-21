//! Tests for the node's capability-authenticated SFTP endpoint.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use ed25519_dalek::SigningKey;
use jiff::Timestamp;
use leaf_kernel::clock::{Clock, FixedClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance, GrantPublicKey};
use leaf_kernel::id::{ServerId, UserId};
use node_protocol::session_auth::{SessionValidatePayload, SessionValidateResultPayload};
use node_protocol::tunnel::TunnelKind;

use super::{
    SftpEndpoint, SftpFilesystem, SftpFilesystems, SftpLoginAttempt, SftpPanelValidator,
    SftpSessionCloseReason,
};
use crate::files::{FileEntry, FileKind, RootPath};
use crate::grants::{NODE_GRANT_AUDIENCE, NodeGrantAuthority};

const NODE: &str = "node-1";
const PROVIDER_ID: &str = "leaf-sftp-1";
const SFTP_ACTION: &str = "tunnel.sftp";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public_key(key: &SigningKey) -> GrantPublicKey {
    GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
}

fn instance() -> GrantInstance {
    GrantInstance::new("vm", PROVIDER_ID).expect("a valid instance")
}

fn token_for(
    key: &SigningKey,
    node: &str,
    action: &str,
    instance: Option<GrantInstance>,
    issued_at: i64,
    expires_at: i64,
) -> String {
    let mut claims = GrantClaims::new(NODE_GRANT_AUDIENCE, node, action, issued_at, expires_at)
        .expect("valid claims")
        .single_use();
    if let Some(instance) = instance {
        claims = claims.with_instance(instance);
    }
    claims.sign(key).expect("signs the grant")
}

struct FakePanel {
    allowed: bool,
    user_id: Option<String>,
    server_id: Option<String>,
    reason: Option<String>,
    requests: Mutex<Vec<SessionValidatePayload>>,
}

impl FakePanel {
    fn allowing(user_id: UserId, server_id: ServerId) -> Self {
        Self {
            allowed: true,
            user_id: Some(user_id.to_string()),
            server_id: Some(server_id.to_string()),
            reason: None,
            requests: Mutex::new(Vec::new()),
        }
    }

    fn allowing_without_identity() -> Self {
        Self {
            allowed: true,
            user_id: None,
            server_id: None,
            reason: None,
            requests: Mutex::new(Vec::new()),
        }
    }

    fn denying(reason: &str) -> Self {
        Self {
            allowed: false,
            user_id: None,
            server_id: None,
            reason: Some(reason.to_owned()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<SessionValidatePayload> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl SftpPanelValidator for FakePanel {
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError> {
        let request_id = request.request_id().to_owned();
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let mut result =
            SessionValidateResultPayload::new(request_id, self.allowed, self.reason.as_deref())
                .expect("a valid result");
        if let Some(user_id) = &self.user_id {
            result = result.with_user_id(user_id.clone());
        }
        if let Some(server_id) = &self.server_id {
            result = result.with_server_id(server_id.clone());
        }
        Ok(result)
    }
}

#[derive(Default)]
struct FakeFilesystem {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    directories: Mutex<BTreeSet<String>>,
    calls: AtomicUsize,
}

impl FakeFilesystem {
    fn seed(&self, path: &str, data: &[u8]) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_owned(), data.to_vec());
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn entry(path: &str, data: &[u8]) -> FileEntry {
        FileEntry {
            path: path.to_owned(),
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            kind: FileKind::File,
            size_bytes: u64::try_from(data.len()).unwrap_or(u64::MAX),
            permissions: "644".to_owned(),
            modified_at_unix_ms: 0,
            editable: true,
        }
    }
}

#[async_trait]
impl SftpFilesystem for FakeFilesystem {
    async fn list(&self, path: &RootPath) -> Result<Vec<FileEntry>, DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let prefix = format!("{}/", path.as_str().trim_end_matches('/'));
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(files
            .iter()
            .filter(|(candidate, _)| {
                candidate
                    .strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.contains('/'))
            })
            .map(|(candidate, data)| Self::entry(candidate, data))
            .collect())
    }

    async fn read(&self, path: &RootPath) -> Result<Vec<u8>, DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path.as_str())
            .cloned()
            .ok_or_else(|| DomainError::not_found("file"))
    }

    async fn write(&self, path: &RootPath, data: &[u8]) -> Result<(), DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.as_str().to_owned(), data.to_vec());
        Ok(())
    }

    async fn create_directory(&self, path: &RootPath) -> Result<(), DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.directories
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.as_str().to_owned());
        Ok(())
    }

    async fn remove(&self, path: &RootPath) -> Result<(), DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let removed = self
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path.as_str())
            .is_some()
            || self
                .directories
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(path.as_str());
        if removed {
            Ok(())
        } else {
            Err(DomainError::not_found("file"))
        }
    }

    async fn rename(&self, from: &RootPath, to: &RootPath) -> Result<(), DomainError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let data = files
            .remove(from.as_str())
            .ok_or_else(|| DomainError::not_found("file"))?;
        files.insert(to.as_str().to_owned(), data);
        Ok(())
    }
}

#[derive(Default)]
struct FakeFilesystems {
    filesystems: Mutex<BTreeMap<String, Arc<FakeFilesystem>>>,
    opens: AtomicUsize,
}

impl FakeFilesystems {
    fn add(&self, instance: &GrantInstance, filesystem: Arc<FakeFilesystem>) {
        self.filesystems
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(instance.id().to_owned(), filesystem);
    }

    fn opens(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl SftpFilesystems for FakeFilesystems {
    async fn open(&self, instance: &GrantInstance) -> Result<Arc<dyn SftpFilesystem>, DomainError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        self.filesystems
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(instance.id())
            .cloned()
            .map(|filesystem| filesystem as Arc<dyn SftpFilesystem>)
            .ok_or_else(|| DomainError::not_found("instance"))
    }
}

struct Fixture {
    key: SigningKey,
    clock: FixedClock,
    panel: Arc<FakePanel>,
    filesystems: Arc<FakeFilesystems>,
    endpoint: Arc<SftpEndpoint>,
}

impl Fixture {
    fn new(panel: FakePanel) -> Self {
        let key = signing_key(7);
        let at = Timestamp::from_second(1_000).expect("a valid timestamp");
        let clock = FixedClock::new(at);
        let authority = Arc::new(
            NodeGrantAuthority::for_node(public_key(&key), NODE).expect("a valid authority"),
        );
        let panel = Arc::new(panel);
        let filesystems = Arc::new(FakeFilesystems::default());
        let endpoint = Arc::new(SftpEndpoint::new(
            authority,
            Arc::clone(&panel) as Arc<dyn SftpPanelValidator>,
            Arc::clone(&filesystems) as Arc<dyn SftpFilesystems>,
            Arc::new(clock.clone()),
        ));
        Self {
            key,
            clock,
            panel,
            filesystems,
            endpoint,
        }
    }

    fn token(&self) -> String {
        token_for(&self.key, NODE, SFTP_ACTION, Some(instance()), 1_000, 1_060)
    }

    fn now(&self) -> Timestamp {
        self.clock.now()
    }
}

fn attempt(token: &str) -> SftpLoginAttempt {
    SftpLoginAttempt::new("leaf-user@server", token).expect("a valid attempt")
}

#[tokio::test]
async fn refuses_a_missing_or_malformed_capability() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));

    let error = SftpLoginAttempt::new("leaf-user@server", "")
        .expect_err("an empty secret is refused at the boundary");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "secret",
            ..
        }
    ));
    let error = SftpLoginAttempt::new("", "token")
        .expect_err("an empty username is refused at the boundary");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "username",
            ..
        }
    ));

    let attempt = attempt("not-a-capability");
    let error = fixture
        .endpoint
        .connect(&attempt)
        .await
        .expect_err("a malformed capability is refused");
    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.panel.requests(), Vec::new());
    assert_eq!(fixture.filesystems.opens(), 0);
}

#[tokio::test]
async fn refuses_an_expired_capability_before_consulting_the_panel() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let token = token_for(
        &fixture.key,
        NODE,
        SFTP_ACTION,
        Some(instance()),
        1_000,
        1_030,
    );
    fixture.clock.advance(31);

    let error = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect_err("an expired capability is refused");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.panel.requests(), Vec::new());
    assert_eq!(fixture.filesystems.opens(), 0);
}

#[tokio::test]
async fn refuses_a_capability_for_another_node_action_or_without_an_instance() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));

    for token in [
        token_for(
            &fixture.key,
            "other-node",
            SFTP_ACTION,
            Some(instance()),
            1_000,
            1_060,
        ),
        token_for(
            &fixture.key,
            NODE,
            "tunnel.console",
            Some(instance()),
            1_000,
            1_060,
        ),
        token_for(&fixture.key, NODE, SFTP_ACTION, None, 1_000, 1_060),
    ] {
        let error = fixture
            .endpoint
            .connect(&attempt(&token))
            .await
            .expect_err("a capability bound elsewhere is refused");
        assert_eq!(error, DomainError::Forbidden);
    }

    assert_eq!(fixture.panel.requests(), Vec::new());
    assert_eq!(fixture.filesystems.opens(), 0);
}

#[tokio::test]
async fn refuses_a_replayed_capability() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();
    let attempt = attempt(&token);

    let session = fixture
        .endpoint
        .connect(&attempt)
        .await
        .expect("the first presentation is accepted");
    session.close().expect("the session closes");

    let error = fixture
        .endpoint
        .connect(&attempt)
        .await
        .expect_err("the second presentation is refused");
    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.panel.requests().len(), 1);
    assert_eq!(fixture.filesystems.opens(), 1);
}

#[tokio::test]
async fn consults_the_panel_with_the_capability_and_login() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();

    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");

    let requests = fixture.panel.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.kind(), TunnelKind::Sftp);
    assert_eq!(request.capability_id(), session.capability_id());
    assert_eq!(request.session_id(), session.id().as_str());
    assert_eq!(request.username(), Some("leaf-user@server"));
    assert_eq!(request.action(), Some(SFTP_ACTION));
    assert_ne!(request.request_id(), "");
    let bound = request.instance().expect("the request names the instance");
    assert_eq!(bound.kind(), "vm");
    assert_eq!(bound.id(), PROVIDER_ID);
}

#[tokio::test]
async fn refuses_when_the_panel_denies_the_login() {
    let fixture = Fixture::new(FakePanel::denying("the user lacks file.sftp"));
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();

    let error = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect_err("a denied login is refused");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(fixture.panel.requests().len(), 1);
    assert_eq!(fixture.filesystems.opens(), 0);
    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());
    assert_eq!(fixture.endpoint.audit_records(), Vec::new());
}

#[tokio::test]
async fn refuses_when_the_panel_allows_without_identity() {
    let fixture = Fixture::new(FakePanel::allowing_without_identity());
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();

    let error = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect_err("an allowed login without a user and server is refused");

    assert!(matches!(error, DomainError::Unavailable(_)));
    assert_eq!(fixture.filesystems.opens(), 0);
    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());
}

#[tokio::test]
async fn refuses_an_unknown_instance_after_the_panel_allows() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let token = fixture.token();

    let error = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect_err("an instance the node does not host is refused");

    assert_eq!(error, DomainError::not_found("instance"));
    assert_eq!(fixture.filesystems.opens(), 1);
    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());
    assert_eq!(fixture.endpoint.audit_records(), Vec::new());
}

#[tokio::test]
async fn serves_files_through_the_instance_filesystem_when_allowed() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    filesystem.seed("/data/hello.txt", b"hello");
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();

    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");

    let entries = session
        .list("/data")
        .await
        .expect("list serves the fake filesystem");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "hello.txt");

    let content = session
        .read("/data/hello.txt")
        .await
        .expect("read serves the fake filesystem");
    assert_eq!(content, b"hello");

    session
        .write("/data/new.txt", b"world")
        .await
        .expect("write stores in the fake filesystem");
    assert_eq!(
        session
            .read("/data/new.txt")
            .await
            .expect("read returns the written bytes"),
        b"world"
    );
    session
        .create_directory("/data/dir")
        .await
        .expect("mkdir creates the directory");
    session
        .rename("/data/new.txt", "/data/moved.txt")
        .await
        .expect("rename moves the file");
    session
        .remove("/data/moved.txt")
        .await
        .expect("remove deletes the file");

    assert_eq!(filesystem.calls(), 7);
    session.close().expect("the session closes");
}

#[tokio::test]
async fn path_traversal_is_refused_before_the_filesystem() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();
    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");

    let error = session
        .read("../etc/passwd")
        .await
        .expect_err("a path outside the instance root is refused");

    assert!(matches!(
        error,
        DomainError::Validation { field: "path", .. }
    ));
    assert_eq!(filesystem.calls(), 0);
}

#[tokio::test]
async fn revocation_closes_the_active_session_and_records_audit() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    filesystem.seed("/data/hello.txt", b"hello");
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();
    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");
    let session_id = session.id().clone();
    let capability_id = session.capability_id().to_owned();
    let mut closed = session.closed();

    let revoked = fixture.endpoint.revoke_capability(&capability_id);

    assert_eq!(revoked, vec![session_id.clone()]);
    assert!(closed.changed().await.is_ok());
    assert_eq!(*closed.borrow(), Some(SftpSessionCloseReason::Revoked));
    let error = session
        .read("/data/hello.txt")
        .await
        .expect_err("a revoked session serves nothing");
    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(filesystem.calls(), 0);
    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());

    let audit = fixture.endpoint.audit_records();
    assert_eq!(audit.len(), 1);
    let record = &audit[0];
    assert_eq!(record.session_id(), &session_id);
    assert_eq!(record.capability_id(), capability_id);
    assert_eq!(record.user_id(), user);
    assert_eq!(record.server_id(), server);
    assert_eq!(record.node_id(), NODE);
    assert_eq!(record.opened_at(), fixture.now());
    assert_eq!(record.closed_at(), fixture.now());
    assert_eq!(record.bytes_in(), 0);
    assert_eq!(record.bytes_out(), 0);
    assert_eq!(record.reason(), SftpSessionCloseReason::Revoked);
}

#[tokio::test]
async fn revoke_instance_closes_only_its_sessions() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let first = instance();
    let second = GrantInstance::new("vm", "leaf-sftp-2").expect("a valid instance");
    let first_fs = Arc::new(FakeFilesystem::default());
    first_fs.seed("/data/hello.txt", b"first");
    let second_fs = Arc::new(FakeFilesystem::default());
    second_fs.seed("/data/hello.txt", b"second");
    fixture.filesystems.add(&first, Arc::clone(&first_fs));
    fixture.filesystems.add(&second, Arc::clone(&second_fs));

    let first_token = token_for(
        &fixture.key,
        NODE,
        SFTP_ACTION,
        Some(first.clone()),
        1_000,
        1_060,
    );
    let second_token = token_for(&fixture.key, NODE, SFTP_ACTION, Some(second), 1_000, 1_060);
    let first_session = fixture
        .endpoint
        .connect(&attempt(&first_token))
        .await
        .expect("the first login is allowed");
    let second_session = fixture
        .endpoint
        .connect(&attempt(&second_token))
        .await
        .expect("the second login is allowed");

    let revoked = fixture.endpoint.revoke_instance(&first);

    assert_eq!(revoked, vec![first_session.id().clone()]);
    assert!(first_session.read("/data/hello.txt").await.is_err());
    assert_eq!(
        second_session
            .read("/data/hello.txt")
            .await
            .expect("the other instance keeps serving"),
        b"second"
    );
    assert_eq!(
        fixture.endpoint.active_sessions(),
        vec![second_session.id().clone()]
    );
}

#[tokio::test]
async fn closing_the_session_records_bytes_and_reason() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    filesystem.seed("/data/hello.txt", b"hello");
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();
    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");

    assert_eq!(
        session
            .read("/data/hello.txt")
            .await
            .expect("read serves five bytes"),
        b"hello"
    );
    session
        .write("/data/new.txt", b"world")
        .await
        .expect("write stores five bytes");
    session.close().expect("the session closes");

    let audit = fixture.endpoint.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].bytes_in(), 5);
    assert_eq!(audit[0].bytes_out(), 5);
    assert_eq!(audit[0].reason(), SftpSessionCloseReason::ClosedByClient);
    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());
}

#[tokio::test]
async fn dropping_the_session_closes_it_and_records_audit() {
    let user = UserId::new();
    let server = ServerId::new();
    let fixture = Fixture::new(FakePanel::allowing(user, server));
    let filesystem = Arc::new(FakeFilesystem::default());
    fixture
        .filesystems
        .add(&instance(), Arc::clone(&filesystem));
    let token = fixture.token();
    let session = fixture
        .endpoint
        .connect(&attempt(&token))
        .await
        .expect("the login is allowed");
    assert_eq!(
        fixture.endpoint.active_sessions(),
        vec![session.id().clone()]
    );

    drop(session);

    assert_eq!(fixture.endpoint.active_sessions(), Vec::new());
    let audit = fixture.endpoint.audit_records();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].reason(), SftpSessionCloseReason::ClosedByClient);
}
