//! Test doubles for the ports `kernel` owns, behind the `fakes` feature.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};

use crate::cipher::SecretCipher;
use crate::clock::Clock;
use crate::error::DomainError;

/// A clock pinned to one instant, for tests that assert on timestamps.
#[derive(Debug, Clone)]
pub struct FixedClock(Arc<Mutex<Timestamp>>);

impl FixedClock {
    /// A clock that always reports `at`, until [`FixedClock::advance`] moves it.
    #[must_use]
    pub fn new(at: Timestamp) -> Self {
        Self(Arc::new(Mutex::new(at)))
    }

    /// Move the clock forward by `seconds`.
    ///
    /// Tests that need a later reading advance the clock instead of sleeping.
    pub fn advance(&self, seconds: i64) {
        *self.lock() += SignedDuration::from_secs(seconds);
    }

    /// A poisoned lock still holds a valid instant, so the fake recovers it
    /// instead of panicking: a panicking test must not turn into a panicking
    /// fake.
    fn lock(&self) -> std::sync::MutexGuard<'_, Timestamp> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        *self.lock()
    }
}

/// A [`SecretCipher`] for tests: reverses the characters, so the stored value
/// is never the plaintext while still round-tripping.
#[derive(Debug, Default)]
pub struct ReverseCipher;

impl SecretCipher for ReverseCipher {
    fn encrypt(&self, plaintext: &str) -> Result<String, DomainError> {
        Ok(plaintext.chars().rev().collect())
    }

    fn decrypt(&self, ciphertext: &str) -> Result<String, DomainError> {
        Ok(ciphertext.chars().rev().collect())
    }
}

/// A [`crate::archive::BackupArchiveStore`] that keeps archives in memory.
#[derive(Debug, Default)]
pub struct InMemoryArchiveStore {
    archives: Mutex<Vec<(String, Vec<u8>)>>,
}

impl InMemoryArchiveStore {
    /// Every archive location written so far, in order.
    #[must_use]
    pub fn locations(&self) -> Vec<String> {
        self.archives
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(location, _)| location.clone())
            .collect()
    }

    /// The bytes written at `location`.
    #[must_use]
    pub fn archive(&self, location: &str) -> Option<Vec<u8>> {
        self.archives
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(stored, _)| stored == location)
            .map(|(_, bytes)| bytes.clone())
    }
}

#[async_trait::async_trait]
impl crate::archive::BackupArchiveStore for InMemoryArchiveStore {
    async fn store(&self, name: &str, bytes: &[u8]) -> Result<String, DomainError> {
        let location = format!("/var/lib/leaf/backups/{name}");
        self.archives
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((location.clone(), bytes.to_vec()));
        Ok(location)
    }
}

/// A [`Mailer`] that records every delivered message, and can be told to fail.
#[derive(Debug, Default)]
pub struct RecordingMailer {
    messages: Mutex<Vec<crate::mail::OutgoingMail>>,
    fail: Mutex<Option<String>>,
}

impl RecordingMailer {
    /// Every message delivered so far.
    #[must_use]
    pub fn messages(&self) -> Vec<crate::mail::OutgoingMail> {
        self.messages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Make every delivery fail with this reason.
    pub fn fail_with(&self, reason: Option<String>) {
        *self.fail.lock().unwrap_or_else(PoisonError::into_inner) = reason;
    }
}

#[async_trait::async_trait]
impl crate::mail::Mailer for RecordingMailer {
    async fn send(&self, mail: &crate::mail::OutgoingMail) -> Result<(), DomainError> {
        if let Some(reason) = self
            .fail
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Err(DomainError::unavailable(reason));
        }
        self.messages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(mail.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_moves_the_reported_instant() {
        let at: Timestamp = "2026-12-15T10:00:00Z".parse().expect("a valid timestamp");
        let clock = FixedClock::new(at);

        clock.advance(90);

        assert_eq!(
            clock.now(),
            "2026-12-15T10:01:30Z".parse::<Timestamp>().expect("valid")
        );
    }
}
