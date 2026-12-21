//! A validated panel request to open one tunnel stream.

use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;

use super::TunnelKind;

/// One validated tunnel open request, matching the wire payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelRequest {
    stream_id: u32,
    kind: TunnelKind,
    capability_token: String,
    instance: Option<GrantInstance>,
    resource: Option<String>,
    size: Option<u64>,
}

impl TunnelRequest {
    /// Build an open request for a non-zero stream id and a non-blank token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero stream id or a blank
    /// capability token.
    pub fn new(
        stream_id: u32,
        kind: TunnelKind,
        capability_token: impl Into<String>,
    ) -> Result<Self, DomainError> {
        if stream_id == 0 {
            return Err(DomainError::validation("stream_id", "must be non-zero"));
        }
        let capability_token = capability_token.into();
        if capability_token.trim().is_empty() {
            return Err(DomainError::validation("capability_token", "blank"));
        }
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
    pub fn with_instance(mut self, instance: GrantInstance) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Bind the request to one path or object.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, DomainError> {
        let resource = resource.into();
        if resource.trim().is_empty() {
            return Err(DomainError::validation("resource", "blank"));
        }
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
    pub fn instance(&self) -> Option<&GrantInstance> {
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
