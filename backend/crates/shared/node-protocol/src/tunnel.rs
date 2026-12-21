//! Typed payloads for the unified tunnel streams carried as control messages.
//!
//! A tunnel open names the stream, its kind, the panel-signed capability token
//! that authorizes it, and the optional instance, resource, and size bindings
//! the capability must match. The node answers with `TunnelOpened` or
//! `TunnelRejected`; both ends close a stream with `TunnelClose`, and the panel
//! revokes active streams with `TunnelRevoked`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;

/// The scoped stream kinds the unified tunnel carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    /// Console input, output, and resize.
    Console,
    /// Opaque RFB bytes for a VNC session.
    Vnc,
    /// File listing, reads, writes, uploads, and downloads.
    File,
    /// Streamed backup archives.
    Backup,
    /// Instance transfer progress and bytes.
    Transfer,
    /// Install-log output.
    InstallLog,
    /// Panel-terminated SFTP gateway relay.
    Sftp,
    /// Activity, callbacks, and node events.
    Events,
}

impl TunnelKind {
    /// Every stream kind, in snapshot order.
    #[must_use]
    pub fn all() -> [Self; 8] {
        [
            Self::Console,
            Self::Vnc,
            Self::File,
            Self::Backup,
            Self::Transfer,
            Self::InstallLog,
            Self::Sftp,
            Self::Events,
        ]
    }

    /// The stable `snake_case` name the wire and error messages use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::File => "file",
            Self::Backup => "backup",
            Self::Transfer => "transfer",
            Self::InstallLog => "install_log",
            Self::Sftp => "sftp",
            Self::Events => "events",
        }
    }

    /// The capability action a stream of this kind requires.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Console => "tunnel.console",
            Self::Vnc => "tunnel.vnc",
            Self::File => "tunnel.file",
            Self::Backup => "tunnel.backup",
            Self::Transfer => "tunnel.transfer",
            Self::InstallLog => "tunnel.install_log",
            Self::Sftp => "tunnel.sftp",
            Self::Events => "tunnel.events",
        }
    }
}

impl fmt::Display for TunnelKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TunnelKind {
    type Err = ProtocolError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::all()
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| ProtocolError::Malformed(format!("unknown tunnel kind `{text}`")))
    }
}

/// The wire form of a grant's instance binding: kind plus provider id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelInstanceRef {
    kind: String,
    id: String,
}

impl TunnelInstanceRef {
    /// Build an instance reference, refusing a blank kind or id.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when either field is blank.
    pub fn new(kind: impl Into<String>, id: impl Into<String>) -> Result<Self, ProtocolError> {
        let kind = kind.into();
        let id = id.into();
        require_text("instance kind", &kind)?;
        require_text("instance id", &id)?;
        Ok(Self { kind, id })
    }

    /// The instance kind name.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The provider id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The panel's request to open one tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelOpenPayload {
    stream_id: u32,
    kind: TunnelKind,
    capability_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<TunnelInstanceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resource: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
}

impl TunnelOpenPayload {
    /// Build an open request for a non-zero `stream_id`, a kind, and a
    /// non-blank capability token.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id or a blank
    /// token.
    pub fn new(
        stream_id: u32,
        kind: TunnelKind,
        capability_token: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        require_stream_id(stream_id)?;
        let capability_token = capability_token.into();
        require_text("capability token", &capability_token)?;
        Ok(Self {
            stream_id,
            kind,
            capability_token,
            instance: None,
            resource: None,
            size: None,
        })
    }

    /// Bind the request to one instance.
    #[must_use]
    pub fn with_instance(mut self, instance: TunnelInstanceRef) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Bind the request to one path or object.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, ProtocolError> {
        let resource = resource.into();
        require_text("resource", &resource)?;
        self.resource = Some(resource);
        Ok(self)
    }

    /// Cap the request at `size` bytes.
    #[must_use]
    pub fn with_size(mut self, size: u64) -> Self {
        self.size = Some(size);
        self
    }

    /// The stream id the panel chose.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The stream kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The panel-signed capability token.
    #[must_use]
    pub fn capability_token(&self) -> &str {
        &self.capability_token
    }

    /// The instance binding, when any.
    #[must_use]
    pub fn instance(&self) -> Option<&TunnelInstanceRef> {
        self.instance.as_ref()
    }

    /// The path or object binding, when any.
    #[must_use]
    pub fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }

    /// The size cap in bytes, when any.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }
}

/// The node's acceptance of one tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelOpenedPayload {
    stream_id: u32,
}

impl TunnelOpenedPayload {
    /// Build an acceptance for a non-zero stream id.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id.
    pub fn new(stream_id: u32) -> Result<Self, ProtocolError> {
        require_stream_id(stream_id)?;
        Ok(Self { stream_id })
    }

    /// The stream id the node accepted.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }
}

/// The node's typed refusal to open one tunnel stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelRejectedPayload {
    stream_id: u32,
    code: String,
    message: String,
}

impl TunnelRejectedPayload {
    /// Build a refusal with a stable code and a human-readable reason.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id or a blank
    /// code or message.
    pub fn new(
        stream_id: u32,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        require_stream_id(stream_id)?;
        let code = code.into();
        let message = message.into();
        require_text("rejection code", &code)?;
        require_text("rejection message", &message)?;
        Ok(Self {
            stream_id,
            code,
            message,
        })
    }

    /// The refused stream id.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The stable refusal code, matching `TunnelError::code`.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The human-readable reason.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Closing one tunnel stream. The panel sends only the stream id; the node
/// fills `code` and `message` when it closes a stream itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelClosePayload {
    stream_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

impl TunnelClosePayload {
    /// The panel's request to close a stream, with no reason attached.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id.
    pub fn panel(stream_id: u32) -> Result<Self, ProtocolError> {
        Self::new(stream_id, None, None)
    }

    /// Build a close carrying an optional reason code and message.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id or a blank
    /// code or message.
    pub fn new(
        stream_id: u32,
        code: Option<&str>,
        message: Option<&str>,
    ) -> Result<Self, ProtocolError> {
        require_stream_id(stream_id)?;
        if let Some(code) = code {
            require_text("close code", code)?;
        }
        if let Some(message) = message {
            require_text("close message", message)?;
        }
        Ok(Self {
            stream_id,
            code: code.map(str::to_owned),
            message: message.map(str::to_owned),
        })
    }

    /// The closed stream id.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The stable close reason code, when the node initiated the close.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The human-readable close reason, when any.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

/// The panel's revocation of a capability or of every stream on an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelRevokedPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capability_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<TunnelInstanceRef>,
}

impl TunnelRevokedPayload {
    /// Revoke one capability by its grant id.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the id is blank.
    pub fn capability(capability_id: impl Into<String>) -> Result<Self, ProtocolError> {
        let capability_id = capability_id.into();
        require_text("capability id", &capability_id)?;
        Ok(Self {
            capability_id: Some(capability_id),
            instance: None,
        })
    }

    /// Revoke every stream bound to one instance.
    #[must_use]
    pub fn for_instance(instance: TunnelInstanceRef) -> Self {
        Self {
            capability_id: None,
            instance: Some(instance),
        }
    }

    /// Build a revocation naming a capability id, an instance, or both.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when neither is present or the
    /// capability id is blank.
    pub fn new(
        capability_id: Option<&str>,
        instance: Option<TunnelInstanceRef>,
    ) -> Result<Self, ProtocolError> {
        if let Some(capability_id) = capability_id {
            require_text("capability id", capability_id)?;
        }
        if capability_id.is_none() && instance.is_none() {
            return Err(ProtocolError::Malformed(
                "a revocation must name a capability id or an instance".to_owned(),
            ));
        }
        Ok(Self {
            capability_id: capability_id.map(str::to_owned),
            instance,
        })
    }

    /// The revoked capability id, when any.
    #[must_use]
    pub fn capability_id(&self) -> Option<&str> {
        self.capability_id.as_deref()
    }

    /// The revoked instance, when any.
    #[must_use]
    pub fn instance(&self) -> Option<&TunnelInstanceRef> {
        self.instance.as_ref()
    }
}

fn require_stream_id(stream_id: u32) -> Result<(), ProtocolError> {
    if stream_id == 0 {
        return Err(ProtocolError::Malformed(
            "a tunnel stream id must be non-zero".to_owned(),
        ));
    }
    Ok(())
}

fn require_text(field: &str, value: &str) -> Result<(), ProtocolError> {
    if value.trim().is_empty() {
        return Err(ProtocolError::Malformed(format!("{field} is blank")));
    }
    Ok(())
}
