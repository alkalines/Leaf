//! A bounded, node-indexed cache of active E2EE sessions.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock};

use crate::DEFAULT_MAX_SESSIONS;
use crate::Session;

/// Active sessions keyed by session id and indexed by node id.
pub struct SessionCache {
    max_sessions: usize,
    sessions: RwLock<HashMap<[u8; 16], Arc<Session>>>,
    by_node: RwLock<HashMap<String, HashSet<[u8; 16]>>>,
}

impl std::fmt::Debug for SessionCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionCache")
            .field("max_sessions", &self.max_sessions)
            .field("sessions", &self.len())
            .finish_non_exhaustive()
    }
}

impl Default for SessionCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_SESSIONS)
    }
}

impl SessionCache {
    /// Build a cache holding at most `max_sessions` sessions.
    #[must_use]
    pub fn new(max_sessions: usize) -> Self {
        Self {
            max_sessions: max_sessions.max(1),
            sessions: RwLock::new(HashMap::new()),
            by_node: RwLock::new(HashMap::new()),
        }
    }

    /// Insert a session, evicting the oldest session when the cache is full.
    ///
    /// Returns `true` when an older session was evicted.
    pub fn insert(&self, session: Arc<Session>) -> bool {
        let session_id = session.session_id();
        let node_id = session.node_id().to_owned();
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut evicted = false;
        if !sessions.contains_key(&session_id)
            && sessions.len() >= self.max_sessions
            && let Some((oldest_id, _)) = sessions
                .iter()
                .min_by_key(|(_, candidate)| candidate.created_at_ms())
                .map(|(id, session)| (*id, session.created_at_ms()))
            && let Some(old) = sessions.remove(&oldest_id)
        {
            if let Some(ids) = self
                .by_node
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .get_mut(old.node_id())
            {
                ids.remove(&oldest_id);
            }
            evicted = true;
        }
        sessions.insert(session_id, session);
        drop(sessions);
        self.by_node
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(node_id)
            .or_default()
            .insert(session_id);
        evicted
    }

    /// Look up a session by its identifier.
    #[must_use]
    pub fn get(&self, session_id: &[u8; 16]) -> Option<Arc<Session>> {
        self.sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(session_id)
            .cloned()
    }

    /// Look up an active session bound to `node_id`, newest first.
    #[must_use]
    pub fn find_for_node(&self, node_id: &str) -> Option<Arc<Session>> {
        self.find_for_node_with_role(node_id, None)
    }

    /// Look up an active session bound to `node_id` with `role`, newest first.
    #[must_use]
    pub fn find_for_node_with_role(
        &self,
        node_id: &str,
        role: Option<crate::Role>,
    ) -> Option<Arc<Session>> {
        let ids = self
            .by_node
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(node_id)
            .cloned()
            .unwrap_or_default();
        let sessions = self.sessions.read().unwrap_or_else(PoisonError::into_inner);
        ids.into_iter()
            .filter_map(|id| sessions.get(&id).cloned())
            .filter(|session| role.is_none_or(|role| session.role() == role))
            .max_by_key(|session| session.created_at_ms())
    }

    /// Remove one session.
    pub fn remove(&self, session_id: &[u8; 16]) -> Option<Arc<Session>> {
        let removed = self
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(session_id)?;
        if let Some(ids) = self
            .by_node
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(removed.node_id())
        {
            ids.remove(session_id);
        }
        Some(removed)
    }

    /// Remove every session bound to `node_id`; returns how many were closed.
    pub fn revoke_node(&self, node_id: &str) -> usize {
        let ids = self
            .by_node
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(node_id)
            .unwrap_or_default();
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut closed = 0;
        for id in ids {
            if sessions.remove(&id).is_some() {
                closed += 1;
            }
        }
        closed
    }

    /// The number of cached sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether the cache holds no sessions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The number of sessions bound to `node_id`.
    #[must_use]
    pub fn node_session_count(&self, node_id: &str) -> usize {
        self.by_node
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(node_id)
            .map_or(0, HashSet::len)
    }

    /// Remove every session.
    pub fn clear(&self) {
        self.sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.by_node
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}
