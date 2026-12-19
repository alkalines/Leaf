//! SFTP credential validation and throttling for the Wings shim.

use std::sync::PoisonError;

use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{ActivityEvent, SFTP_FAILURE_LIMIT, SFTP_FAILURE_WINDOW_SECS, SftpAccess, Shim};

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

/// Why an SFTP login was refused.
pub(crate) enum SftpFailure {
    /// Too many failed logins in the window.
    Throttled,
    /// The username, server, password, or key did not match.
    InvalidCredentials,
    /// The user exists but lacks the `file.sftp` permission.
    Denied { server: String, user: String },
}

impl Shim {
    /// Validate one SFTP login and update the failure throttle and activity log.
    pub(crate) fn authenticate_sftp(
        &self,
        caller: &str,
        request: &SftpRequest,
    ) -> Result<Value, SftpFailure> {
        let now = self.now();
        let key = request.username.as_str();
        if self.sftp_throttled(key, now) {
            return Err(SftpFailure::Throttled);
        }

        match self.validate_sftp(caller, request) {
            Ok(response) => {
                self.clear_sftp_failures(key);
                Ok(response)
            }
            Err(failure) => {
                self.record_sftp_failure(key, now);
                if let SftpFailure::Denied { server, user } = &failure {
                    self.record_activity(ActivityEvent {
                        event: "server:sftp.deny".to_owned(),
                        server: server.clone(),
                        user: Some(user.clone()),
                        ip: Some(request.ip.clone()),
                        properties: json!({ "reason": "the user lacks file.sftp" }),
                    });
                }
                Err(failure)
            }
        }
    }

    fn validate_sftp(&self, caller: &str, request: &SftpRequest) -> Result<Value, SftpFailure> {
        let Some((username, server_ref)) = request.username.rsplit_once('.') else {
            return Err(SftpFailure::InvalidCredentials);
        };

        // The username names a server on the calling node, by full uuid or
        // short identifier; another node's server is not visible here.
        let server = {
            let servers = self.servers.read().unwrap_or_else(PoisonError::into_inner);
            servers
                .values()
                .find(|entry| {
                    entry.node == caller
                        && (entry.record.uuid == server_ref || entry.short_id == server_ref)
                })
                .map(|entry| entry.record.uuid.clone())
        }
        .ok_or(SftpFailure::InvalidCredentials)?;

        let account = {
            let accounts = self
                .sftp_accounts
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            accounts
                .iter()
                .find(|account| account.username == username && account.server == server)
                .cloned()
        }
        .ok_or(SftpFailure::InvalidCredentials)?;

        let authenticated = match request.kind.as_str() {
            "public_key" => account
                .ssh_keys
                .iter()
                .any(|key| key.trim() == request.password.trim()),
            "password" => account
                .password
                .as_deref()
                .is_some_and(|password| password == request.password),
            _ => false,
        };
        if !authenticated {
            return Err(SftpFailure::InvalidCredentials);
        }

        match &account.access {
            SftpAccess::Owner | SftpAccess::Admin => Ok(json!({
                "server": server,
                "user": account.username,
                "permissions": ["*"],
            })),
            SftpAccess::Subuser { permissions } => {
                if !permissions
                    .iter()
                    .any(|permission| permission == "file.sftp")
                {
                    return Err(SftpFailure::Denied {
                        server,
                        user: account.username,
                    });
                }
                Ok(json!({
                    "server": server,
                    "user": account.username,
                    "permissions": permissions,
                }))
            }
        }
    }

    fn sftp_throttled(&self, key: &str, now: Timestamp) -> bool {
        let mut failures = self
            .sftp_failures
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entries) = failures.get_mut(key) else {
            return false;
        };
        let cutoff = now - SignedDuration::from_secs(SFTP_FAILURE_WINDOW_SECS);
        entries.retain(|at| *at > cutoff);
        entries.len() >= SFTP_FAILURE_LIMIT
    }

    fn record_sftp_failure(&self, key: &str, now: Timestamp) {
        self.sftp_failures
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key.to_owned())
            .or_default()
            .push(now);
    }

    fn clear_sftp_failures(&self, key: &str) {
        self.sftp_failures
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}
