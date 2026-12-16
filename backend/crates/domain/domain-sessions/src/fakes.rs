//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};

use crate::repository::SessionRepository;
use crate::session::DeviceSession;

/// A [`SessionRepository`] that keeps sessions in memory.
#[derive(Debug, Default)]
pub struct InMemorySessionRepository {
    sessions: Mutex<Vec<DeviceSession>>,
}

impl InMemorySessionRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<DeviceSession>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl SessionRepository for InMemorySessionRepository {
    async fn create(&self, session: &DeviceSession) -> Result<(), DomainError> {
        self.lock().push(session.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: SessionId) -> Result<Option<DeviceSession>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|session| session.id() == id)
            .cloned())
    }

    async fn update(&self, session: &DeviceSession) -> Result<(), DomainError> {
        let mut sessions = self.lock();
        let stored = sessions
            .iter_mut()
            .find(|stored| stored.id() == session.id())
            .ok_or_else(|| DomainError::not_found("session"))?;
        *stored = session.clone();
        Ok(())
    }

    async fn delete(&self, id: SessionId) -> Result<bool, DomainError> {
        let mut sessions = self.lock();
        let before = sessions.len();
        sessions.retain(|session| session.id() != id);
        Ok(sessions.len() != before)
    }

    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<DeviceSession>, DomainError> {
        let mut listed: Vec<DeviceSession> = self
            .lock()
            .iter()
            .filter(|session| session.user_id() == user_id)
            .cloned()
            .collect();
        listed.sort_by_key(|session| std::cmp::Reverse(session.created_at()));
        Ok(listed)
    }

    async fn delete_others(
        &self,
        user_id: UserId,
        keep: Option<SessionId>,
    ) -> Result<u64, DomainError> {
        let mut sessions = self.lock();
        let before = sessions.len();
        sessions.retain(|session| session.user_id() != user_id || Some(session.id()) == keep);
        Ok(u64::try_from(before - sessions.len()).unwrap_or(u64::MAX))
    }

    async fn delete_by_user(&self, user_id: UserId) -> Result<u64, DomainError> {
        let mut sessions = self.lock();
        let before = sessions.len();
        sessions.retain(|session| session.user_id() != user_id);
        Ok(u64::try_from(before - sessions.len()).unwrap_or(u64::MAX))
    }
}
