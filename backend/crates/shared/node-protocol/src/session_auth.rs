//! Typed payloads for direct VNC and SFTP session authorization.
//!
//! Traffic-heavy VNC and SFTP sessions connect directly to a node with a
//! panel-issued capability. Before relaying bytes, the node asks the panel to
//! confirm the session is still allowed and the panel can revoke active direct
//! sessions when permissions or credentials change.

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;
use crate::tunnel::{TunnelInstanceRef, TunnelKind};

/// A node's request that the panel validate one direct session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionValidatePayload {
    request_id: String,
    session_id: String,
    capability_id: String,
    kind: TunnelKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<TunnelInstanceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    username: Option<String>,
}

impl SessionValidatePayload {
    /// Build a validation request for one direct session.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when an identifier or kind is
    /// blank.
    pub fn new(
        request_id: impl Into<String>,
        session_id: impl Into<String>,
        capability_id: impl Into<String>,
        kind: TunnelKind,
        instance: Option<TunnelInstanceRef>,
    ) -> Result<Self, ProtocolError> {
        let request_id = request_id.into();
        let session_id = session_id.into();
        let capability_id = capability_id.into();
        require_text("request id", &request_id)?;
        require_text("session id", &session_id)?;
        require_text("capability id", &capability_id)?;
        Ok(Self {
            request_id,
            session_id,
            capability_id,
            kind,
            instance,
            action: None,
            username: None,
        })
    }

    /// Bind the validation request to the capability action the node checked.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the action is blank.
    pub fn with_action(mut self, action: impl Into<String>) -> Result<Self, ProtocolError> {
        let action = action.into();
        require_text("action", &action)?;
        self.action = Some(action);
        Ok(self)
    }

    /// Bind the validation request to the account a client presented.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the username is blank.
    pub fn with_username(mut self, username: impl Into<String>) -> Result<Self, ProtocolError> {
        let username = username.into();
        require_text("username", &username)?;
        self.username = Some(username);
        Ok(self)
    }

    /// The correlation identifier for the answer.
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// The node-chosen direct session identifier.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The capability the client presented.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// The direct session kind (`vnc` or `sftp`).
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The instance binding, when the session names one.
    #[must_use]
    pub fn instance(&self) -> Option<&TunnelInstanceRef> {
        self.instance.as_ref()
    }

    /// The capability action, when the node supplied it.
    #[must_use]
    pub fn action(&self) -> Option<&str> {
        self.action.as_deref()
    }

    /// The account a client presented, when the session kind names one.
    #[must_use]
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }
}

/// The panel's answer to one direct-session validation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionValidateResultPayload {
    request_id: String,
    allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server_id: Option<String>,
}

impl SessionValidateResultPayload {
    /// Build an allow or refusal answer for `request_id`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the request id is blank or a
    /// refusal carries no reason.
    pub fn new(
        request_id: impl Into<String>,
        allowed: bool,
        reason: Option<&str>,
    ) -> Result<Self, ProtocolError> {
        let request_id = request_id.into();
        require_text("request id", &request_id)?;
        if let Some(reason) = reason {
            require_text("reason", reason)?;
        }
        if !allowed && reason.is_none() {
            return Err(ProtocolError::Malformed(
                "a refused validation must carry a reason".to_owned(),
            ));
        }
        Ok(Self {
            request_id,
            allowed,
            reason: reason.map(str::to_owned),
            user_id: None,
            server_id: None,
        })
    }

    /// The correlation identifier of the validation request.
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// Whether the panel allows the direct session.
    #[must_use]
    pub fn allowed(&self) -> bool {
        self.allowed
    }

    /// Why the session was refused, when it was.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Bind the authenticated panel user, when the session names one.
    #[must_use]
    pub fn with_user_id(mut self, user_id: impl Into<String>) -> Self {
        self.user_id = Some(user_id.into());
        self
    }

    /// Bind the panel server the session targets, when known.
    #[must_use]
    pub fn with_server_id(mut self, server_id: impl Into<String>) -> Self {
        self.server_id = Some(server_id.into());
        self
    }

    /// The authenticated panel user, when the panel resolved one.
    #[must_use]
    pub fn user_id(&self) -> Option<&str> {
        self.user_id.as_deref()
    }

    /// The panel server the session targets, when known.
    #[must_use]
    pub fn server_id(&self) -> Option<&str> {
        self.server_id.as_deref()
    }
}

/// The panel's revocation of a direct VNC or SFTP session capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRevokedPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capability_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<TunnelInstanceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<TunnelKind>,
    reason: String,
}

impl SessionRevokedPayload {
    /// Build a revocation naming a capability, an instance, or both.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when neither target is present or
    /// the reason is blank.
    pub fn new(
        capability_id: Option<&str>,
        instance: Option<TunnelInstanceRef>,
        kind: Option<TunnelKind>,
        reason: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        if let Some(capability_id) = capability_id {
            require_text("capability id", capability_id)?;
        }
        if capability_id.is_none() && instance.is_none() {
            return Err(ProtocolError::Malformed(
                "a revocation must name a capability id or an instance".to_owned(),
            ));
        }
        let reason = reason.into();
        require_text("reason", &reason)?;
        Ok(Self {
            capability_id: capability_id.map(str::to_owned),
            instance,
            kind,
            reason,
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

    /// The direct session kind, when the revocation targets one kind.
    #[must_use]
    pub fn kind(&self) -> Option<TunnelKind> {
        self.kind
    }

    /// Why the panel revoked the session.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

fn require_text(field: &str, value: &str) -> Result<(), ProtocolError> {
    if value.trim().is_empty() {
        return Err(ProtocolError::Malformed(format!("{field} is blank")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_payloads_round_trip_and_require_reasons_on_refusal() {
        let instance = TunnelInstanceRef::new("vm", "leaf-1").expect("valid instance");
        let request = SessionValidatePayload::new(
            "req-1",
            "session-1",
            "capability-1",
            TunnelKind::Vnc,
            Some(instance.clone()),
        )
        .expect("valid request")
        .with_action("tunnel.vnc")
        .expect("valid action");

        let encoded = serde_json::to_value(&request).expect("encodes");
        let decoded: SessionValidatePayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, request);
        assert_eq!(decoded.request_id(), "req-1");
        assert_eq!(decoded.session_id(), "session-1");
        assert_eq!(decoded.capability_id(), "capability-1");
        assert_eq!(decoded.kind(), TunnelKind::Vnc);
        assert_eq!(decoded.instance(), Some(&instance));
        assert_eq!(decoded.action(), Some("tunnel.vnc"));

        assert!(SessionValidateResultPayload::new("req-1", false, None).is_err());
        let refused = SessionValidateResultPayload::new("req-1", false, Some("permission changed"))
            .expect("refusal with reason");
        assert!(!refused.allowed());
        assert_eq!(refused.reason(), Some("permission changed"));
    }

    #[test]
    fn revocation_requires_a_target_and_reason() {
        assert!(SessionRevokedPayload::new(None, None, None, "x").is_err());
        assert!(SessionRevokedPayload::new(Some("cap-1"), None, None, " ").is_err());
        let revoked = SessionRevokedPayload::new(
            Some("cap-1"),
            None,
            Some(TunnelKind::Sftp),
            "credential rotated",
        )
        .expect("valid revocation");
        assert_eq!(revoked.capability_id(), Some("cap-1"));
        assert_eq!(revoked.kind(), Some(TunnelKind::Sftp));
        assert_eq!(revoked.reason(), "credential rotated");
    }
}
