//! Data-port tickets: minting and verifying the short-lived, single-use
//! credential the panel hands the browser for one instance and one action.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// How long a minted ticket stays valid, in seconds (under a minute).
pub const TICKET_TTL_SECONDS: u64 = 45;

/// How many failed verifications inside the window trigger throttling.
pub const TICKET_FAILURE_LIMIT: usize = 5;

/// The window in which failed ticket attempts count, in seconds.
pub const TICKET_FAILURE_WINDOW_SECS: i64 = 60;

/// What a ticket authorizes on the node's data port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketAction {
    /// A text console session.
    Console,
    /// A VNC session.
    Vnc,
    /// A file download.
    Download,
    /// A file upload.
    Upload,
}

impl TicketAction {
    /// The wire name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }
}

/// The claims a ticket carries, signed with the node secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketClaims {
    /// The instance the ticket names.
    pub instance: String,
    /// The one action the ticket authorizes.
    pub action: TicketAction,
    /// The file path for a file transfer, when the action is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: i64,
    /// The single-use nonce.
    pub nonce: String,
}

/// A freshly minted ticket and its expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintedTicket {
    /// The signed ticket the browser presents.
    pub ticket: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: i64,
}

/// Why a ticket was refused or could not be minted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TicketError {
    /// The ticket is malformed or its signature does not match.
    #[error("the ticket is invalid or tampered")]
    Invalid,
    /// The ticket is past its expiry.
    #[error("the ticket has expired")]
    Expired,
    /// The ticket names another instance.
    #[error("the ticket names another instance")]
    WrongInstance,
    /// The ticket authorizes another action.
    #[error("the ticket authorizes another action")]
    WrongAction,
    /// The ticket names another file path.
    #[error("the ticket names another path")]
    WrongPath,
    /// The ticket was already used.
    #[error("the ticket was already used")]
    Reused,
    /// Too many failed ticket attempts; the caller must wait.
    #[error("too many failed ticket attempts; retry in {retry_after_seconds} seconds")]
    Throttled {
        /// Seconds the caller must wait.
        retry_after_seconds: u64,
    },
    /// A mint input failed validation.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The offending field.
        field: &'static str,
        /// Why it is invalid.
        reason: String,
    },
}

impl From<TicketError> for DomainError {
    fn from(error: TicketError) -> Self {
        match error {
            TicketError::Throttled {
                retry_after_seconds,
            } => DomainError::rate_limited(retry_after_seconds),
            TicketError::Validation { field, reason } => DomainError::validation(field, reason),
            _ => DomainError::Forbidden,
        }
    }
}

/// Mints and verifies the node's data-port tickets.
pub struct TicketManager {
    secret: Vec<u8>,
    clock: Arc<dyn Clock>,
    next_nonce: AtomicU64,
    used: Mutex<HashSet<String>>,
    failures: Mutex<VecDeque<i64>>,
}

impl std::fmt::Debug for TicketManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TicketManager")
            .finish_non_exhaustive()
    }
}

impl TicketManager {
    /// Build a ticket manager signing with `secret` and reading `clock`.
    #[must_use]
    pub fn new(secret: impl Into<Vec<u8>>, clock: Arc<dyn Clock>) -> Self {
        Self {
            secret: secret.into(),
            clock,
            next_nonce: AtomicU64::new(0),
            used: Mutex::new(HashSet::new()),
            failures: Mutex::new(VecDeque::new()),
        }
    }

    /// Mint a ticket scoped to one instance, one action, and for a file
    /// transfer one path.
    ///
    /// # Errors
    ///
    /// Returns [`TicketError::Validation`] for a blank instance, a file
    /// action without a path, or a non-file action that names a path.
    pub fn mint(
        &self,
        instance: &str,
        action: TicketAction,
        path: Option<&str>,
    ) -> Result<MintedTicket, TicketError> {
        if instance.trim().is_empty() {
            return Err(TicketError::Validation {
                field: "instance",
                reason: "must not be blank".to_owned(),
            });
        }
        let path = match action {
            TicketAction::Console | TicketAction::Vnc => {
                if path.is_some_and(|path| !path.is_empty()) {
                    return Err(TicketError::Validation {
                        field: "path",
                        reason: "only a file ticket names a path".to_owned(),
                    });
                }
                None
            }
            TicketAction::Download | TicketAction::Upload => {
                let path = path
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| TicketError::Validation {
                        field: "path",
                        reason: "a file ticket requires a path".to_owned(),
                    })?;
                Some(path.to_owned())
            }
        };
        let now_ms = self.clock.now().as_millisecond();
        let expires_at_unix_ms =
            now_ms.saturating_add(i64::try_from(TICKET_TTL_SECONDS * 1_000).unwrap_or(45_000));
        let nonce = format!(
            "{:x}-{:x}",
            now_ms,
            self.next_nonce.fetch_add(1, Ordering::SeqCst)
        );
        let claims = TicketClaims {
            instance: instance.to_owned(),
            action,
            path,
            expires_at_unix_ms,
            nonce,
        };
        let payload = serde_json::to_vec(&claims).map_err(|_| TicketError::Invalid)?;
        let encoded = URL_SAFE_NO_PAD.encode(&payload);
        let signature = self.sign(encoded.as_bytes())?;
        Ok(MintedTicket {
            ticket: format!("{encoded}.{}", URL_SAFE_NO_PAD.encode(signature)),
            expires_at_unix_ms,
        })
    }

    /// Verify a ticket for one instance, one action and, for a file transfer,
    /// one path, consuming its single-use nonce on success.
    ///
    /// # Errors
    ///
    /// Returns the matching [`TicketError`] for an invalid, expired,
    /// mis-scoped, reused, or throttled ticket.
    pub fn verify(
        &self,
        ticket: &str,
        instance: &str,
        action: TicketAction,
        path: Option<&str>,
    ) -> Result<TicketClaims, TicketError> {
        let now_ms = self.clock.now().as_millisecond();
        self.check_throttle(now_ms)?;
        match self.verify_inner(ticket, instance, action, path, now_ms) {
            Ok(claims) => {
                self.clear_failures();
                Ok(claims)
            }
            Err(error) => {
                if !matches!(
                    error,
                    TicketError::Throttled { .. } | TicketError::Validation { .. }
                ) {
                    self.record_failure(now_ms);
                }
                Err(error)
            }
        }
    }

    fn verify_inner(
        &self,
        ticket: &str,
        instance: &str,
        action: TicketAction,
        path: Option<&str>,
        now_ms: i64,
    ) -> Result<TicketClaims, TicketError> {
        let (encoded, signature) = ticket.split_once('.').ok_or(TicketError::Invalid)?;
        let signature = URL_SAFE_NO_PAD
            .decode(signature)
            .map_err(|_| TicketError::Invalid)?;
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).map_err(|_| TicketError::Invalid)?;
        mac.update(encoded.as_bytes());
        mac.verify_slice(&signature)
            .map_err(|_| TicketError::Invalid)?;
        let payload = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| TicketError::Invalid)?;
        let claims: TicketClaims =
            serde_json::from_slice(&payload).map_err(|_| TicketError::Invalid)?;
        if now_ms >= claims.expires_at_unix_ms {
            return Err(TicketError::Expired);
        }
        if claims.instance != instance {
            return Err(TicketError::WrongInstance);
        }
        if claims.action != action {
            return Err(TicketError::WrongAction);
        }
        if claims.path.as_deref() != path {
            return Err(TicketError::WrongPath);
        }
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if !used.insert(claims.nonce.clone()) {
            return Err(TicketError::Reused);
        }
        Ok(claims)
    }

    fn sign(&self, data: &[u8]) -> Result<Vec<u8>, TicketError> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).map_err(|_| TicketError::Invalid)?;
        mac.update(data);
        Ok(mac.finalize().into_bytes().to_vec())
    }

    fn check_throttle(&self, now_ms: i64) -> Result<(), TicketError> {
        let window_ms = TICKET_FAILURE_WINDOW_SECS * 1_000;
        let mut failures = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        failures.retain(|at| now_ms.saturating_sub(*at) < window_ms);
        if failures.len() >= TICKET_FAILURE_LIMIT {
            let oldest = failures.front().copied().unwrap_or(now_ms);
            let retry_ms = oldest_retry(oldest, window_ms, now_ms).max(1);
            let retry_after_seconds = u64::try_from((retry_ms + 999) / 1_000).unwrap_or(1).max(1);
            return Err(TicketError::Throttled {
                retry_after_seconds,
            });
        }
        Ok(())
    }

    fn record_failure(&self, now_ms: i64) {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(now_ms);
    }

    fn clear_failures(&self) {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

fn oldest_retry(oldest: i64, window_ms: i64, now_ms: i64) -> i64 {
    oldest.saturating_add(window_ms).saturating_sub(now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use leaf_kernel::clock::Clock;
    use leaf_kernel::fakes::FixedClock;
    use std::sync::Arc;

    fn manager() -> (TicketManager, Arc<FixedClock>) {
        let clock = Arc::new(FixedClock::new(
            "2026-12-22T10:00:00Z".parse().expect("a timestamp"),
        ));
        let clock_trait: Arc<dyn Clock> = clock.clone();
        (TicketManager::new("node-secret", clock_trait), clock)
    }

    fn minted(manager: &TicketManager, instance: &str, action: TicketAction) -> MintedTicket {
        let path = match action {
            TicketAction::Download | TicketAction::Upload => Some("/server.properties"),
            TicketAction::Console | TicketAction::Vnc => None,
        };
        manager
            .mint(instance, action, path)
            .expect("a minted ticket")
    }

    #[test]
    fn a_valid_ticket_verifies_and_expires_under_a_minute() {
        let (manager, clock) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        let now_ms = clock.now().as_millisecond();
        let ttl_ms = minted.expires_at_unix_ms - now_ms;
        assert!(
            (0..60_000).contains(&ttl_ms),
            "the ticket expires under a minute: {ttl_ms}ms"
        );

        let claims = manager
            .verify(&minted.ticket, "game-1", TicketAction::Console, None)
            .expect("a valid ticket");
        assert_eq!(claims.instance, "game-1");
        assert_eq!(claims.action, TicketAction::Console);
        assert_eq!(claims.path, None);
        assert_eq!(claims.expires_at_unix_ms, minted.expires_at_unix_ms);
    }

    #[test]
    fn a_file_ticket_carries_its_path() {
        let (manager, _) = manager();
        let minted = minted(&manager, "game-1", TicketAction::Download);
        let claims = manager
            .verify(
                &minted.ticket,
                "game-1",
                TicketAction::Download,
                Some("/server.properties"),
            )
            .expect("a valid file ticket");
        assert_eq!(claims.path.as_deref(), Some("/server.properties"));

        let error = manager
            .verify(
                &minted.ticket,
                "game-1",
                TicketAction::Download,
                Some("/other.txt"),
            )
            .expect_err("another path");
        assert_eq!(error, TicketError::WrongPath);
    }

    #[test]
    fn a_wrong_action_is_refused() {
        let (manager, _) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        let error = manager
            .verify(&minted.ticket, "game-1", TicketAction::Vnc, None)
            .expect_err("a wrong action");
        assert_eq!(error, TicketError::WrongAction);
    }

    #[test]
    fn another_instance_is_refused() {
        let (manager, _) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        let error = manager
            .verify(&minted.ticket, "game-2", TicketAction::Console, None)
            .expect_err("another instance");
        assert_eq!(error, TicketError::WrongInstance);
    }

    #[test]
    fn an_expired_ticket_is_refused() {
        let (manager, clock) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        clock.advance(46);
        let error = manager
            .verify(&minted.ticket, "game-1", TicketAction::Console, None)
            .expect_err("an expired ticket");
        assert_eq!(error, TicketError::Expired);
    }

    #[test]
    fn a_ticket_works_once() {
        let (manager, _) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        manager
            .verify(&minted.ticket, "game-1", TicketAction::Console, None)
            .expect("the first use");
        let error = manager
            .verify(&minted.ticket, "game-1", TicketAction::Console, None)
            .expect_err("the reused ticket");
        assert_eq!(error, TicketError::Reused);
    }

    #[test]
    fn a_tampered_ticket_is_refused() {
        let (manager, _) = manager();
        let minted = manager
            .mint("game-1", TicketAction::Console, None)
            .expect("minted");
        let mut tampered = minted.ticket.clone();
        let replacement = if tampered.ends_with('A') { 'B' } else { 'A' };
        tampered.pop();
        tampered.push(replacement);

        let error = manager
            .verify(&tampered, "game-1", TicketAction::Console, None)
            .expect_err("a tampered ticket");
        assert_eq!(error, TicketError::Invalid);
    }

    #[test]
    fn a_series_of_failures_is_throttled() {
        let (manager, _) = manager();
        let valid = minted(&manager, "game-1", TicketAction::Console);
        let tampered = format!("{}x", valid.ticket);
        for _ in 0..TICKET_FAILURE_LIMIT {
            assert_eq!(
                manager
                    .verify(&tampered, "game-1", TicketAction::Console, None)
                    .expect_err("a failed attempt"),
                TicketError::Invalid
            );
        }
        let error = manager
            .verify(&valid.ticket, "game-1", TicketAction::Console, None)
            .expect_err("a throttled attempt");
        assert!(
            matches!(error, TicketError::Throttled { retry_after_seconds } if retry_after_seconds >= 1),
            "{error:?}"
        );
    }

    #[test]
    fn minting_a_file_ticket_without_a_path_is_refused() {
        let (manager, _) = manager();
        let error = manager
            .mint("game-1", TicketAction::Download, None)
            .expect_err("a file ticket needs a path");
        assert!(matches!(error, TicketError::Validation { .. }), "{error:?}");
    }

    #[test]
    fn ticket_keys_are_derived_from_node_identity_and_unique() {
        let first = pq_envelope::IdentityKeypair::generate().expect("node identity");
        let second = pq_envelope::IdentityKeypair::generate().expect("node identity");
        let key = pq_envelope::derive_node_ticket_key(&first).expect("derived");
        let same = pq_envelope::derive_node_ticket_key(&first).expect("derived");
        let other = pq_envelope::derive_node_ticket_key(&second).expect("derived");
        assert_eq!(key, same);
        assert_ne!(key, other);
    }
}
