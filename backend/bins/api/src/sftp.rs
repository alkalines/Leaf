//! The panel's SFTP server: sessions authenticate against the credentials the
//! panel generated (`leaf-<user_id>`), and the filesystem is the server's files
//! on its node, reached through the node exec primitive.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context as _;
use app_platform::ToolsService;
use domain_nodes::gateway::FileEntry;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status,
    StatusCode,
};
use russh_sftp::server::Handler as SftpHandler;
use tokio::sync::Mutex;

/// The SSH server factory handed to `russh`.
#[derive(Clone)]
struct SftpServer {
    tools: Arc<ToolsService>,
    sessions: Arc<SftpSessions>,
}

/// The active SFTP sessions, so credential rotation or removal can cut them
/// off at their next operation. Uses a std mutex: it is never held across an
/// await, and it is touched from async handlers.
pub struct SftpSessions {
    credentials: Arc<dyn domain_platform::tools_ports::SftpCredentialStore>,
    active: std::sync::Mutex<Vec<(ServerId, UserId, Arc<AtomicBool>)>>,
}

impl SftpSessions {
    /// Build the session registry over the credential store it revokes from.
    #[must_use]
    pub fn new(credentials: Arc<dyn domain_platform::tools_ports::SftpCredentialStore>) -> Self {
        Self {
            credentials,
            active: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(ServerId, UserId, Arc<AtomicBool>)>> {
        self.active.lock().expect("no task panics while holding it")
    }
    fn register(&self, server_id: ServerId, user_id: UserId) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(true));
        self.lock().push((server_id, user_id, Arc::clone(&flag)));
        flag
    }

    fn unregister(&self, server_id: ServerId, user_id: UserId, flag: &Arc<AtomicBool>) {
        self.lock()
            .retain(|(stored_server, stored_user, stored_flag)| {
                !(*stored_server == server_id
                    && *stored_user == user_id
                    && Arc::ptr_eq(stored_flag, flag))
            });
    }

    /// Mark every session for a credential as revoked.
    pub fn revoke(&self, server_id: ServerId, user_id: UserId) {
        self.lock().retain(|(stored_server, stored_user, flag)| {
            if *stored_server == server_id && *stored_user == user_id {
                flag.store(false, Ordering::Relaxed);
                false
            } else {
                true
            }
        });
    }

    #[cfg(test)]
    fn active_count(&self) -> usize {
        self.lock().len()
    }
}

#[async_trait::async_trait]
impl domain_access::SftpRevoker for SftpSessions {
    async fn revoke_sftp(&self, server_id: ServerId, user_id: UserId) -> Result<(), DomainError> {
        // Delete the credential first so a login or subsystem check racing
        // with the revocation cannot pass on a row that is about to vanish.
        let deleted = self.credentials.revoke_credential(server_id, user_id).await;
        // Cut live sessions even when the row delete failed.
        self.revoke(server_id, user_id);
        deleted
    }
}

/// One SSH connection's handler.
struct SftpSession {
    tools: Arc<ToolsService>,
    sessions: Arc<SftpSessions>,
    credential: Option<(ServerId, UserId)>,
    channels: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
}

/// Start the SFTP server on `host:port` and serve until it fails.
///
/// # Errors
///
/// Returns the bind/parse failure, the host-key generation failure, or the
/// transport failure.
pub async fn serve(
    bind: &str,
    tools: Arc<ToolsService>,
    sessions: Arc<SftpSessions>,
) -> anyhow::Result<()> {
    let (host, port) = bind
        .rsplit_once(':')
        .context("SFTP_BIND must be host:port")?;
    let port: u16 = port.parse().context("SFTP_BIND port must be a number")?;
    let key = PrivateKey::random(&mut rand010::rng(), Algorithm::Ed25519)
        .context("generating the SFTP host key")?;
    let config = russh::server::Config {
        auth_rejection_time: Duration::from_secs(3),
        auth_rejection_time_initial: Some(Duration::from_secs(1)),
        keys: vec![key],
        ..Default::default()
    };
    let mut server = SftpServer { tools, sessions };
    server
        .run_on_address(Arc::new(config), (host.to_owned(), port))
        .await
        .context("serving SFTP")?;
    Ok(())
}

impl russh::server::Server for SftpServer {
    type Handler = SftpSession;

    fn new_client(&mut self, _: Option<SocketAddr>) -> SftpSession {
        SftpSession {
            tools: Arc::clone(&self.tools),
            sessions: Arc::clone(&self.sessions),
            credential: None,
            channels: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "the russh Handler trait is async; keeping async fn matches its shape"
)]
impl russh::server::Handler for SftpSession {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        match self.tools.authenticate_sftp_username(user, password).await {
            Ok(credential) => {
                self.credential = Some((credential.server_id(), credential.user_id()));
                Ok(Auth::Accept)
            }
            Err(_) => Ok(Auth::reject()),
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().await.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.close(channel)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if name != "sftp" {
            session.channel_failure(channel_id)?;
            return Ok(());
        }
        let Some((server_id, user_id)) = self.credential else {
            session.channel_failure(channel_id)?;
            return Ok(());
        };
        let Some(channel) = self.channels.lock().await.remove(&channel_id) else {
            session.channel_failure(channel_id)?;
            return Ok(());
        };
        // A credential revoked between login and this subsystem request must
        // not open a fresh session.
        if !self
            .tools
            .has_sftp_credentials(server_id, user_id)
            .await
            .unwrap_or(false)
        {
            session.channel_failure(channel_id)?;
            return Ok(());
        }
        let active = self.sessions.register(server_id, user_id);
        let handler = SftpFilesystem::new(
            Arc::clone(&self.tools),
            server_id,
            user_id,
            Arc::clone(&active),
        );
        russh_sftp::server::run(channel.into_stream(), handler).await;
        self.sessions.unregister(server_id, user_id, &active);
        Ok(())
    }
}

/// An open file or directory handle.
enum OpenHandle {
    File {
        path: String,
        write: bool,
        permissions: String,
        data: Vec<u8>,
    },
    Dir {
        path: String,
        entries: Option<Vec<File>>,
    },
}

/// The SFTP filesystem mapped onto one server's files on its node.
struct SftpFilesystem {
    tools: Arc<ToolsService>,
    server_id: ServerId,
    user_id: UserId,
    active: Arc<AtomicBool>,
    next_handle: u64,
    handles: HashMap<Vec<u8>, OpenHandle>,
}

impl SftpFilesystem {
    fn new(
        tools: Arc<ToolsService>,
        server_id: ServerId,
        user_id: UserId,
        active: Arc<AtomicBool>,
    ) -> Self {
        Self {
            tools,
            server_id,
            user_id,
            active,
            next_handle: 1,
            handles: HashMap::new(),
        }
    }

    /// Refuse every operation once the credential behind the session is gone.
    fn ensure_active(&self) -> Result<(), StatusCode> {
        if self.active.load(Ordering::Relaxed) {
            Ok(())
        } else {
            Err(StatusCode::PermissionDenied)
        }
    }

    fn insert(&mut self, handle: OpenHandle) -> SftpHandle {
        let id = self.next_handle.to_be_bytes().to_vec();
        self.next_handle += 1;
        self.handles.insert(id.clone(), handle);
        SftpHandle::from(id)
    }

    fn handle_path(&self, handle: &SftpHandle) -> Result<String, StatusCode> {
        self.handles
            .get(handle.as_bytes())
            .map(|open| match open {
                OpenHandle::File { path, .. } | OpenHandle::Dir { path, .. } => path.clone(),
            })
            .ok_or(StatusCode::Failure)
    }
}

/// The wire form of a successful status.
fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".to_owned(),
        language_tag: "en-US".to_owned(),
    }
}

/// Map a domain failure onto an SFTP status code.
fn map_error(error: &DomainError) -> StatusCode {
    match error {
        DomainError::NotFound { .. } => StatusCode::NoSuchFile,
        DomainError::Forbidden | DomainError::Validation { .. } => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

/// Resolve a client path against the server root, clamping `..` at `/`.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    }
}

/// The SFTP attributes of a node entry, with the unix type bits included.
fn attributes(entry: &FileEntry) -> FileAttributes {
    let permission_bits = entry
        .permissions
        .parse::<u32>()
        .map_or(0o644, |mode| mode & 0o7777);
    let type_bits = if entry.kind == "directory" {
        0o040_000
    } else {
        0o100_000
    };
    FileAttributes {
        size: Some(entry.size_bytes),
        permissions: Some(type_bits | permission_bits),
        ..FileAttributes::empty()
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "the SFTP Handler trait is async; keeping async fn matches its shape"
)]
impl SftpHandler for SftpFilesystem {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        Ok(Name {
            id,
            files: vec![File::dummy(resolved)],
        })
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        let entry = self
            .tools
            .file_info(self.server_id, &resolved)
            .await
            .map_err(|error| map_error(&error))?
            .ok_or(StatusCode::NoSuchFile)?;
        Ok(Attrs {
            id,
            attrs: attributes(&entry),
        })
    }

    async fn lstat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        self.stat(id, path).await
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        self.ensure_active()?;
        let path = self.handle_path(&handle)?;
        self.stat(id, SftpString::from(path)).await
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        let entry = self
            .tools
            .file_info(self.server_id, &resolved)
            .await
            .map_err(|error| map_error(&error))?
            .ok_or(StatusCode::NoSuchFile)?;
        if entry.kind != "directory" {
            return Err(StatusCode::Failure);
        }
        let handle = self.insert(OpenHandle::Dir {
            path: resolved,
            entries: None,
        });
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        self.ensure_active()?;
        let Some(open) = self.handles.get_mut(handle.as_bytes()) else {
            return Err(StatusCode::Failure);
        };
        let OpenHandle::Dir { path, entries } = open else {
            return Err(StatusCode::Failure);
        };
        if entries.is_some() {
            return Err(StatusCode::Eof);
        }
        *entries = Some(Vec::new());
        let path = path.clone();
        let listed = self
            .tools
            .files(self.user_id, None, self.server_id, &path)
            .await
            .map_err(|error| map_error(&error))?;
        let mut files = vec![
            File::new(".", directory_attributes()),
            File::new("..", directory_attributes()),
        ];
        for entry in listed {
            let name = entry
                .path
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or(&entry.path)
                .to_owned();
            files.push(File::new(name, attributes(&entry)));
        }
        Ok(Name { id, files })
    }

    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        pflags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        self.ensure_active()?;
        let path = normalize(filename.as_str());
        let write = pflags.intersects(
            OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREATE | OpenFlags::TRUNCATE,
        );
        let existing = self
            .tools
            .file_info(self.server_id, &path)
            .await
            .map_err(|error| map_error(&error))?;
        let permissions = attrs
            .permissions
            .map(|mode| format!("{:03o}", mode & 0o777))
            .or_else(|| existing.as_ref().map(|entry| entry.permissions.clone()))
            .unwrap_or_else(|| "644".to_owned());
        let data = if write {
            if pflags.contains(OpenFlags::TRUNCATE) || existing.is_none() {
                Vec::new()
            } else {
                self.tools
                    .read_file_bytes(self.user_id, None, self.server_id, &path)
                    .await
                    .map_err(|error| map_error(&error))?
            }
        } else {
            if existing.is_none() {
                return Err(StatusCode::NoSuchFile);
            }
            self.tools
                .read_file_bytes(self.user_id, None, self.server_id, &path)
                .await
                .map_err(|error| map_error(&error))?
        };
        let handle = self.insert(OpenHandle::File {
            path,
            write,
            permissions,
            data,
        });
        Ok(Handle { id, handle })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        self.ensure_active()?;
        let Some(open) = self.handles.get(handle.as_bytes()) else {
            return Err(StatusCode::Failure);
        };
        let OpenHandle::File { data, .. } = open else {
            return Err(StatusCode::Failure);
        };
        let Ok(start) = usize::try_from(offset) else {
            return Err(StatusCode::Eof);
        };
        if start >= data.len() {
            return Err(StatusCode::Eof);
        }
        let end = start
            .saturating_add(usize::try_from(len).unwrap_or(usize::MAX))
            .min(data.len());
        Ok(Data {
            id,
            data: data[start..end].to_vec(),
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let Some(open) = self.handles.get_mut(handle.as_bytes()) else {
            return Err(StatusCode::Failure);
        };
        let OpenHandle::File {
            write,
            data: buffer,
            ..
        } = open
        else {
            return Err(StatusCode::Failure);
        };
        if !*write {
            return Err(StatusCode::PermissionDenied);
        }
        let start = usize::try_from(offset).map_err(|_| StatusCode::Failure)?;
        let end = start.checked_add(data.len()).ok_or(StatusCode::Failure)?;
        if buffer.len() < end {
            buffer.resize(end, 0);
        }
        buffer[start..end].copy_from_slice(&data);
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let Some(open) = self.handles.remove(handle.as_bytes()) else {
            return Err(StatusCode::Failure);
        };
        if let OpenHandle::File {
            path,
            write: true,
            permissions,
            data,
        } = open
        {
            self.tools
                .write_file(
                    self.user_id,
                    None,
                    self.server_id,
                    &path,
                    &data,
                    &permissions,
                )
                .await
                .map_err(|error| map_error(&error))?;
        }
        Ok(ok(id))
    }

    async fn remove(&mut self, id: u32, filename: SftpString) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let path = normalize(filename.as_str());
        self.tools
            .delete_file(self.user_id, None, self.server_id, &path)
            .await
            .map_err(|error| map_error(&error))?;
        Ok(ok(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: SftpString,
        newpath: SftpString,
    ) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let old = normalize(oldpath.as_str());
        let new = normalize(newpath.as_str());
        self.tools
            .rename_file(self.user_id, None, self.server_id, &old, &new)
            .await
            .map_err(|error| map_error(&error))?;
        Ok(ok(id))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: SftpString,
        _attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        self.tools
            .make_directory(self.user_id, None, self.server_id, &resolved)
            .await
            .map_err(|error| map_error(&error))?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: SftpString) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        self.tools
            .remove_directory(self.user_id, None, self.server_id, &resolved)
            .await
            .map_err(|error| map_error(&error))?;
        Ok(ok(id))
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: SftpString,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let resolved = normalize(path.as_str());
        if let Some(mode) = attrs.permissions {
            self.tools
                .chmod_file(
                    self.user_id,
                    None,
                    self.server_id,
                    &resolved,
                    &format!("{:03o}", mode & 0o777),
                )
                .await
                .map_err(|error| map_error(&error))?;
        }
        Ok(ok(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.ensure_active()?;
        let path = self.handle_path(&handle)?;
        self.setstat(id, SftpString::from(path), attrs).await
    }
}

/// The attributes of the synthetic `.` and `..` directory entries.
fn directory_attributes() -> FileAttributes {
    FileAttributes {
        size: Some(0),
        permissions: Some(0o040_755),
        ..FileAttributes::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_nodes::fakes::FakeNodeGateway;
    use domain_platform::tools_ports::{
        InMemoryApplicationStore, InMemoryContainerStore, InMemorySftpCredentialStore,
        InMemoryVirtAiStore,
    };
    use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
    use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec};
    use leaf_kernel::clock::SystemClock;
    use leaf_kernel::id::NodeId;
    use leaf_kernel::id::UserId;

    async fn fixture() -> (
        Arc<ToolsService>,
        ServerId,
        ServerId,
        Arc<InMemorySftpCredentialStore>,
        Arc<FakeNodeGateway>,
    ) {
        let node_id = NodeId::new();
        let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));
        let servers = Arc::new(InMemoryServerRepository::default());
        let mut server = Server::new(
            ServerId::new(),
            ServerOwner::User(UserId::new()),
            node_id,
            "web-1".to_owned(),
            ServerKind::Container,
            ServerSpec::builder()
                .cores(1)
                .memory_mb(512)
                .disk_gb(5)
                .image("alpine")
                .build()
                .expect("a spec"),
        )
        .expect("a server");
        server.set_provider_id(Some("fake-1".to_owned()));
        let server_id = server.id();
        servers.create(&server).await.expect("stored");
        let mut second = Server::new(
            ServerId::new(),
            server.owner(),
            node_id,
            "web-2".to_owned(),
            ServerKind::Container,
            ServerSpec::builder()
                .cores(1)
                .memory_mb(512)
                .disk_gb(5)
                .image("alpine")
                .build()
                .expect("a spec"),
        )
        .expect("a server");
        second.set_provider_id(Some("fake-2".to_owned()));
        let other_id = second.id();
        servers.create(&second).await.expect("stored");
        let sftp_credentials = Arc::new(InMemorySftpCredentialStore::default());
        let activity = Arc::new(app_operations::ActivityService::new(
            Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
            Arc::new(SystemClock),
        ));
        let tools = Arc::new(ToolsService::new(
            Arc::new(InMemoryContainerStore::default()),
            Arc::clone(&sftp_credentials) as Arc<dyn domain_platform::SftpCredentialStore>,
            Arc::new(InMemoryApplicationStore::default()),
            Arc::new(InMemoryVirtAiStore::default()),
            servers,
            Arc::new(leaf_kernel::fakes::ReverseCipher),
            Arc::new(SystemClock),
            Arc::clone(&gateway) as Arc<dyn domain_nodes::NodeGateway>,
            Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
            Arc::new(FakeJobQueue::default()),
            activity,
        ));
        (tools, server_id, other_id, sftp_credentials, gateway)
    }

    #[tokio::test]
    async fn sftp_credentials_authenticate_by_generated_username() {
        let (tools, server_id, _other_id, _credentials, _gateway) = fixture().await;
        let user = UserId::new();
        let (credential, password) = tools
            .generate_sftp_credentials(user, server_id)
            .await
            .expect("credentials");

        let accepted = tools
            .authenticate_sftp_username(credential.username(), &password)
            .await
            .expect("the generated credentials authenticate");
        assert_eq!(accepted.server_id(), server_id);
        assert!(
            tools
                .authenticate_sftp_username(credential.username(), "wrong")
                .await
                .is_err()
        );
        assert!(
            tools
                .authenticate_sftp_username("leaf-unknown", "x")
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn writing_a_file_through_sftp_writes_it_on_the_node() {
        let (tools, server_id, _other_id, _credentials, gateway) = fixture().await;
        let user = UserId::new();
        let mut filesystem = SftpFilesystem::new(
            Arc::clone(&tools),
            server_id,
            user,
            Arc::new(AtomicBool::new(true)),
        );
        let handle = filesystem
            .open(
                1,
                SftpString::from("/etc/a.txt"),
                OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE,
                FileAttributes::empty(),
            )
            .await
            .expect("open")
            .handle;
        filesystem
            .write(2, handle.clone(), 0, b"hello".to_vec())
            .await
            .expect("write");
        let closed = filesystem.close(3, handle).await.expect("close");
        assert_eq!(closed.status_code, StatusCode::Ok);
        assert_eq!(
            gateway.stored_file("fake-1", "/etc/a.txt"),
            Some(b"hello".to_vec()),
            "the upload reaches the node"
        );
    }

    #[tokio::test]
    async fn reading_listing_and_mutations_map_to_node_commands() {
        let (tools, server_id, _other_id, _credentials, gateway) = fixture().await;
        let user = UserId::new();
        let mut filesystem = SftpFilesystem::new(
            Arc::clone(&tools),
            server_id,
            user,
            Arc::new(AtomicBool::new(true)),
        );
        gateway.seed_directory("fake-1", "/etc", "755");
        gateway.seed_file("fake-1", "/etc/a.txt", b"hello", "644");
        let directory = filesystem
            .opendir(1, SftpString::from("/etc"))
            .await
            .expect("opendir")
            .handle;
        let listed = filesystem
            .readdir(2, directory.clone())
            .await
            .expect("readdir");
        assert!(listed.files.iter().any(|file| file.filename == "."));
        assert!(
            listed.files.iter().any(|file| file.filename == "a.txt"),
            "the seeded file is listed: {:?}",
            listed.files
        );
        assert!(matches!(
            filesystem.readdir(3, directory).await,
            Err(StatusCode::Eof)
        ));

        filesystem
            .mkdir(4, SftpString::from("/etc/new"), FileAttributes::empty())
            .await
            .expect("mkdir");
        filesystem
            .rmdir(5, SftpString::from("/etc/new"))
            .await
            .expect("rmdir");
        filesystem
            .rename(
                6,
                SftpString::from("/etc/a.txt"),
                SftpString::from("/etc/b.txt"),
            )
            .await
            .expect("rename");
        filesystem
            .setstat(
                7,
                SftpString::from("/etc/b.txt"),
                FileAttributes {
                    permissions: Some(0o600),
                    ..FileAttributes::empty()
                },
            )
            .await
            .expect("chmod");
        filesystem
            .remove(8, SftpString::from("/etc/b.txt"))
            .await
            .expect("remove");
    }

    #[tokio::test]
    async fn one_username_reaches_both_servers_by_password() {
        let (tools, server_id, other_id, _credentials, _gateway) = fixture().await;
        let user = UserId::new();
        let (first, first_password) = tools
            .generate_sftp_credentials(user, server_id)
            .await
            .expect("credentials");
        let (second, second_password) = tools
            .generate_sftp_credentials(user, other_id)
            .await
            .expect("credentials");
        assert_eq!(first.username(), second.username());

        let accepted = tools
            .authenticate_sftp_username(first.username(), &second_password)
            .await
            .expect("the second server's password reaches it");
        assert_eq!(accepted.server_id(), other_id);
        let accepted = tools
            .authenticate_sftp_username(first.username(), &first_password)
            .await
            .expect("the first server's password reaches it");
        assert_eq!(accepted.server_id(), server_id);
    }

    #[tokio::test]
    async fn credentials_for_a_deleted_server_no_longer_authenticate() {
        let (tools, server_id, _other_id, credentials, _gateway) = fixture().await;
        let user = UserId::new();
        let (credential, password) = tools
            .generate_sftp_credentials(user, server_id)
            .await
            .expect("credentials");

        // The same credential store, but the server row is gone.
        let orphaned = Arc::new(ToolsService::new(
            Arc::new(InMemoryContainerStore::default()),
            Arc::clone(&credentials) as Arc<dyn domain_platform::SftpCredentialStore>,
            Arc::new(InMemoryApplicationStore::default()),
            Arc::new(InMemoryVirtAiStore::default()),
            Arc::new(InMemoryServerRepository::default()),
            Arc::new(leaf_kernel::fakes::ReverseCipher),
            Arc::new(SystemClock),
            Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
            Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
            Arc::new(FakeJobQueue::default()),
            Arc::new(app_operations::ActivityService::new(
                Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
                Arc::new(SystemClock),
            )),
        ));
        assert!(
            orphaned
                .authenticate_sftp_username(credential.username(), &password)
                .await
                .is_err(),
            "a credential whose server no longer exists is refused"
        );
    }

    #[tokio::test]
    async fn sessions_register_revoke_and_unregister_without_panicking() {
        let (tools, server_id, _other_id, credentials, _gateway) = fixture().await;
        let sessions = SftpSessions::new(
            Arc::clone(&credentials) as Arc<dyn domain_platform::SftpCredentialStore>
        );
        let user = UserId::new();
        let (credential, password) = tools
            .generate_sftp_credentials(user, server_id)
            .await
            .expect("credentials");
        assert!(
            tools
                .has_sftp_credentials(server_id, user)
                .await
                .expect("stored")
        );

        let active = sessions.register(server_id, user);
        assert_eq!(sessions.active_count(), 1);
        let mut filesystem =
            SftpFilesystem::new(Arc::clone(&tools), server_id, user, Arc::clone(&active));
        let listed = filesystem
            .realpath(1, SftpString::from("/etc"))
            .await
            .expect("an active session works");
        assert_eq!(listed.files[0].filename, "/etc");

        domain_access::SftpRevoker::revoke_sftp(&sessions, server_id, user)
            .await
            .expect("revoked");
        assert!(
            matches!(
                filesystem.realpath(2, SftpString::from("/etc")).await,
                Err(StatusCode::PermissionDenied)
            ),
            "a revoked session is refused"
        );
        assert!(
            !tools
                .has_sftp_credentials(server_id, user)
                .await
                .expect("checked"),
            "the credential row is deleted"
        );
        assert!(
            tools
                .authenticate_sftp_username(credential.username(), &password)
                .await
                .is_err(),
            "the revoked password cannot log in again"
        );

        sessions.unregister(server_id, user, &active);
        assert_eq!(sessions.active_count(), 0, "the entry is cleaned up");
    }

    #[test]
    fn normalizes_paths_inside_the_root() {
        assert_eq!(normalize("/"), "/");
        assert_eq!(normalize("/etc/a.txt"), "/etc/a.txt");
        assert_eq!(normalize("etc//a/../b"), "/etc/b");
        assert_eq!(normalize("/../../etc"), "/etc");
        assert_eq!(normalize("."), "/");
    }
}
