//! SFTP authentication forwarding to the panel.
//!
//! Wings posts the login to the shim; the shim forwards it to the panel's
//! `/api/remote/sftp/auth` with the node's own credential, so the node never
//! holds user records, passwords, or SSH keys.

use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Shim;

/// What Wings posts to validate SFTP credentials.
#[derive(Debug, Deserialize)]
pub(crate) struct SftpRequest {
    #[serde(rename = "type", default = "default_kind")]
    kind: String,
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    ip: String,
}

fn default_kind() -> String {
    "password".to_owned()
}

/// One SFTP login forwarded to the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SftpAuthRequest {
    /// `password` or `public_key`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The `user.server` login name.
    pub username: String,
    /// The password or public key.
    pub password: String,
    /// The client address, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
}

/// Why the panel refused or could not answer an SFTP login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpPanelError {
    /// The username, server, password, or key did not match.
    InvalidCredentials,
    /// The login was authenticated but is not allowed SFTP access.
    Denied,
    /// Too many failed logins inside the window.
    Throttled,
    /// The panel could not be reached or answered unexpectedly.
    Unreachable(String),
}

/// The panel's SFTP authentication endpoint.
#[async_trait]
pub trait PanelSftp: Send + Sync {
    /// Forward one login and return the panel's answer.
    ///
    /// # Errors
    ///
    /// Returns the panel's refusal, or [`SftpPanelError::Unreachable`] when the
    /// panel cannot be reached or answers unexpectedly.
    async fn authenticate(&self, request: &SftpAuthRequest) -> Result<Value, SftpPanelError>;
}

/// Forwards SFTP logins to the panel's `/api/remote/sftp/auth` over HTTP.
#[derive(Debug, Clone)]
pub struct HttpPanelSftp {
    url: String,
    credential: String,
    client: reqwest::Client,
}

impl HttpPanelSftp {
    /// Build a forwarder for `base_url` using the node's `credential`.
    #[must_use]
    pub fn new(base_url: &str, credential: impl Into<String>) -> Self {
        let base = base_url.trim_end_matches('/');
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            url: format!("{base}/api/remote/sftp/auth"),
            credential: credential.into(),
            client,
        }
    }
}

#[async_trait]
impl PanelSftp for HttpPanelSftp {
    async fn authenticate(&self, request: &SftpAuthRequest) -> Result<Value, SftpPanelError> {
        let response = self
            .client
            .post(&self.url)
            .bearer_auth(&self.credential)
            .json(request)
            .send()
            .await
            .map_err(|error| SftpPanelError::Unreachable(error.to_string()))?;
        let status = response.status();
        if status == reqwest::StatusCode::OK {
            return response
                .json::<Value>()
                .await
                .map_err(|error| SftpPanelError::Unreachable(error.to_string()));
        }
        match status.as_u16() {
            401 => Err(SftpPanelError::InvalidCredentials),
            403 => Err(SftpPanelError::Denied),
            429 => Err(SftpPanelError::Throttled),
            _ => Err(SftpPanelError::Unreachable(format!(
                "the panel answered HTTP {status}"
            ))),
        }
    }
}

impl Shim {
    /// Forward one SFTP login to the panel.
    pub(crate) async fn authenticate_sftp(
        &self,
        request: &SftpRequest,
    ) -> Result<Value, SftpPanelError> {
        let Some(panel) = self.panel_sftp.as_ref() else {
            return Err(SftpPanelError::Unreachable(
                "the panel SFTP endpoint is not configured".to_owned(),
            ));
        };
        let forwarded = SftpAuthRequest {
            kind: request.kind.clone(),
            username: request.username.clone(),
            password: request.password.clone(),
            ip: (!request.ip.is_empty()).then(|| request.ip.clone()),
        };
        panel.authenticate(&forwarded).await
    }
}
