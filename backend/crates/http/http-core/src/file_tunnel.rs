//! Panel-side file tunnels: panel-signed asymmetric file grants and bounded
//! streaming over the node tunnel.
//!
//! The panel mints single-use grants bound to one node, instance, file path,
//! action (`file.download` or `file.upload`), size cap, and expiry. The node
//! verifies them with public material only; this module only opens and relays
//! the tunnel stream.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use app_servers::NodePqKeySource;
use app_tunnel::{
    TunnelFrame, TunnelKind as AppTunnelKind, TunnelStream, TunnelTransport, TunnelTransportRequest,
};
use domain_nodes::grants::{
    FileGrantAction, GrantPublicKey, GrantVerifier, MintedGrant, NODE_GRANT_AUDIENCE,
    NodeGrantIssuer, NodeGrantSigner,
};
use domain_servers::{Server, ServerRepository};
use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance};
use leaf_kernel::id::NodeId;

/// Largest payload the panel puts in one file tunnel frame.
pub const FILE_FRAME_BYTES: usize = 64 * 1024;

/// Default cap for one file transfer when the panel does not configure one.
pub const DEFAULT_FILE_TRANSFER_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

/// A signed file URL and when it expires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedFileUrl {
    /// The sessionless URL that carries the panel-signed grant.
    pub url: String,
    /// When the grant stops being accepted.
    pub expires_at: Timestamp,
}

/// Opens panel file tunnel streams and verifies signed file grants.
pub struct FileTunnelService {
    transport: Arc<dyn TunnelTransport>,
    issuer: NodeGrantIssuer,
    verifier: GrantVerifier,
    keys: Arc<dyn NodePqKeySource>,
    clock: Arc<dyn Clock>,
    upload_limit_bytes: u64,
    next_stream_id: AtomicU32,
}

impl std::fmt::Debug for FileTunnelService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FileTunnelService")
            .field("upload_limit_bytes", &self.upload_limit_bytes)
            .finish_non_exhaustive()
    }
}

impl FileTunnelService {
    /// Build the service over the panel tunnel transport, grant signer, and
    /// node key source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the grant lifetime is not
    /// positive and [`DomainError::Unavailable`] when the public key is invalid.
    pub fn new(
        transport: Arc<dyn TunnelTransport>,
        signer: Arc<dyn NodeGrantSigner>,
        public_key: GrantPublicKey,
        keys: Arc<dyn NodePqKeySource>,
        clock: Arc<dyn Clock>,
        ttl_seconds: i64,
    ) -> Result<Self, DomainError> {
        let issuer = NodeGrantIssuer::new(signer, Arc::clone(&clock), ttl_seconds)?;
        let verifier = public_key.verifier()?;
        Ok(Self {
            transport,
            issuer,
            verifier,
            keys,
            clock,
            upload_limit_bytes: DEFAULT_FILE_TRANSFER_LIMIT_BYTES,
            next_stream_id: AtomicU32::new(1),
        })
    }

    /// Cap file uploads and signed download grants at `bytes`.
    #[must_use]
    pub fn with_upload_limit_bytes(mut self, bytes: u64) -> Self {
        if bytes > 0 {
            self.upload_limit_bytes = bytes;
        }
        self
    }

    /// The panel's file transfer size cap in bytes.
    #[must_use]
    pub fn upload_limit_bytes(&self) -> u64 {
        self.upload_limit_bytes
    }

    /// Mint a single-use asymmetric grant and return the sessionless URL that
    /// carries it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server has no provider id and
    /// propagates the signing or validation failure.
    pub async fn mint_signed_url(
        &self,
        server: &Server,
        path: &str,
        action: FileGrantAction,
    ) -> Result<SignedFileUrl, DomainError> {
        let instance = instance_for(server)?;
        let minted = self
            .issuer
            .issue_file(
                &server.node_id(),
                action,
                instance,
                path,
                self.upload_limit_bytes,
            )
            .await?;
        let expires_at = Timestamp::from_second(minted.claims.expires_at())
            .map_err(|error| DomainError::validation("expires_at", error.to_string()))?;
        Ok(SignedFileUrl {
            url: format!("/api/v1/signed/files/{}", minted.token),
            expires_at,
        })
    }

    /// Verify a signed URL's grant signature, expiry, and file bindings without
    /// consuming it; the node enforces single-use replay.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed, forged,
    /// expired, or missing a file binding.
    pub fn verify_signed_grant(&self, token: &str) -> Result<GrantClaims, DomainError> {
        let claims = self
            .verifier
            .verify(token)
            .map_err(|_| DomainError::Forbidden)?;
        let now = self.clock.now().as_second();
        let valid = claims.audience() == NODE_GRANT_AUDIENCE
            && claims.is_single_use()
            && !claims.is_expired(self.clock.now())
            && claims.issued_at() <= now + 60
            && claims.instance().is_some()
            && claims.resource().is_some()
            && claims.max_size().is_some()
            && matches!(claims.action(), "file.download" | "file.upload");
        if valid {
            Ok(claims)
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// Find the server a signed grant names by its node and instance binding.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an unparseable node or missing
    /// instance binding, and [`DomainError::NotFound`] when no server matches.
    pub async fn server_for_grant(
        &self,
        claims: &GrantClaims,
        servers: &dyn ServerRepository,
    ) -> Result<Server, DomainError> {
        let node: NodeId = claims
            .node_id()
            .parse()
            .map_err(|_| DomainError::Forbidden)?;
        let instance = claims.instance().ok_or(DomainError::Forbidden)?;
        servers
            .list_by_node(node)
            .await?
            .into_iter()
            .find(|server| {
                server.provider_id() == Some(instance.id())
                    && server.kind().as_str() == instance.kind()
            })
            .ok_or_else(|| DomainError::not_found("server"))
    }

    /// Open a tunnel stream with a signed URL's grant.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the grant names another node or
    /// instance, and propagates the node key and transport failure.
    pub async fn open_signed(
        &self,
        server: &Server,
        token: &str,
        claims: &GrantClaims,
    ) -> Result<FileTunnelHandle, DomainError> {
        let instance = claims.instance().ok_or(DomainError::Forbidden)?;
        let resource = claims.resource().ok_or(DomainError::Forbidden)?;
        let size = claims.max_size().ok_or(DomainError::Forbidden)?;
        if claims.node_id() != server.node_id().to_string() || instance != &instance_for(server)? {
            return Err(DomainError::Forbidden);
        }
        self.open_tunnel(server, token, instance, resource, size)
            .await
    }

    /// Mint a fresh download grant and open its tunnel stream.
    ///
    /// # Errors
    ///
    /// Propagates the server, signing, node key, and transport failures.
    pub async fn open_download(
        &self,
        server: &Server,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileTunnelHandle, DomainError> {
        let minted = self
            .mint_for(server, path, FileGrantAction::Download, max_bytes)
            .await?;
        self.open_minted(server, minted).await
    }

    /// Mint a fresh upload grant and open its tunnel stream.
    ///
    /// # Errors
    ///
    /// Propagates the server, signing, node key, and transport failures.
    pub async fn open_upload(
        &self,
        server: &Server,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileTunnelHandle, DomainError> {
        let minted = self
            .mint_for(server, path, FileGrantAction::Upload, max_bytes)
            .await?;
        self.open_minted(server, minted).await
    }

    async fn mint_for(
        &self,
        server: &Server,
        path: &str,
        action: FileGrantAction,
        max_bytes: u64,
    ) -> Result<MintedGrant, DomainError> {
        let instance = instance_for(server)?;
        self.issuer
            .issue_file(&server.node_id(), action, instance, path, max_bytes)
            .await
    }

    async fn open_minted(
        &self,
        server: &Server,
        minted: MintedGrant,
    ) -> Result<FileTunnelHandle, DomainError> {
        let instance = minted.claims.instance().ok_or(DomainError::Forbidden)?;
        let resource = minted.claims.resource().ok_or(DomainError::Forbidden)?;
        let size = minted.claims.max_size().ok_or(DomainError::Forbidden)?;
        self.open_tunnel(server, &minted.token, instance, resource, size)
            .await
    }

    async fn open_tunnel(
        &self,
        server: &Server,
        token: &str,
        instance: &GrantInstance,
        resource: &str,
        size: u64,
    ) -> Result<FileTunnelHandle, DomainError> {
        let public_key = self.keys.public_key(server.node_id()).await?;
        let stream_id = self.allocate_stream_id();
        let request = TunnelTransportRequest::new(
            server.node_id(),
            public_key,
            stream_id,
            AppTunnelKind::File,
            token.to_owned(),
            instance.clone(),
            Some(resource.to_owned()),
            Some(size),
        );
        let stream = self.transport.open(request).await?;
        Ok(FileTunnelHandle::new(stream))
    }

    fn allocate_stream_id(&self) -> u32 {
        loop {
            let id = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                return id;
            }
        }
    }
}

fn instance_for(server: &Server) -> Result<GrantInstance, DomainError> {
    let provider_id = server
        .provider_id()
        .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?;
    GrantInstance::new(server.kind().as_str(), provider_id).map_err(DomainError::from)
}

/// One live panel-side file tunnel stream.
///
/// Dropping the handle cancels the stream so a disconnected client releases
/// the node attachment.
pub struct FileTunnelHandle {
    stream: Arc<dyn TunnelStream>,
    next_sequence: AtomicU64,
    closed: AtomicBool,
}

impl std::fmt::Debug for FileTunnelHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FileTunnelHandle")
            .field("next_sequence", &self.next_sequence)
            .finish_non_exhaustive()
    }
}

impl FileTunnelHandle {
    fn new(stream: Arc<dyn TunnelStream>) -> Self {
        Self {
            stream,
            next_sequence: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        }
    }

    /// Send one bounded chunk to the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the chunk exceeds the frame
    /// bound and the transport failure when the frame cannot be sent.
    pub async fn send_chunk(&self, data: Vec<u8>) -> Result<(), DomainError> {
        self.send_frame(data, false).await
    }

    /// Send the end-of-input frame to the node.
    ///
    /// # Errors
    ///
    /// Returns the transport failure when the frame cannot be sent.
    pub async fn finish_input(&self) -> Result<(), DomainError> {
        self.send_frame(Vec::new(), true).await
    }

    async fn send_frame(&self, data: Vec<u8>, end: bool) -> Result<(), DomainError> {
        if data.len() > FILE_FRAME_BYTES {
            return Err(DomainError::validation(
                "frame",
                format!(
                    "{} bytes exceeds the {FILE_FRAME_BYTES}-byte frame bound",
                    data.len()
                ),
            ));
        }
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.stream
            .send_frame(TunnelFrame::new(sequence, data, end))
            .await
    }

    /// Receive the next frame from the node, or `None` when the stream ended.
    ///
    /// # Errors
    ///
    /// Returns the transport failure when the stream cannot be read.
    pub async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        self.stream.recv().await
    }

    /// Close the stream and release the node attachment.
    ///
    /// # Errors
    ///
    /// Returns the transport failure when the close cannot be sent.
    pub async fn close(&self) -> Result<(), DomainError> {
        self.closed.store(true, Ordering::SeqCst);
        self.stream.close().await
    }

    /// Cancel the stream immediately.
    pub fn cancel(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.stream.cancel();
    }

    /// Why the node closed the stream, when the transport learned a reason.
    #[must_use]
    pub fn close_reason(&self) -> Option<app_tunnel::TunnelCloseReason> {
        self.stream.close_reason()
    }
}

impl Drop for FileTunnelHandle {
    fn drop(&mut self) {
        if !self.closed.load(Ordering::SeqCst) {
            self.stream.cancel();
        }
    }
}
