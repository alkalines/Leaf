//! Shared handle publishing the current immutable configuration snapshot.

use std::sync::{Arc, RwLock};

use crate::store::ConfigSnapshot;

/// Cloneable handle to the latest applied configuration snapshot.
///
/// Consumers read [`Self::current`] at the start of each operation, so a new
/// applied revision takes effect on the next operation without recreating the
/// consumer. A snapshot is immutable; a swap replaces the published `Arc`
/// atomically.
#[derive(Clone, Debug)]
pub struct ConfigHandle {
    inner: Arc<RwLock<HandleState>>,
}

#[derive(Debug)]
struct HandleState {
    snapshot: Arc<ConfigSnapshot>,
    generation: u64,
}

impl ConfigHandle {
    /// Creates a handle serving `snapshot` at generation zero.
    #[must_use]
    pub fn new(snapshot: ConfigSnapshot) -> Self {
        Self {
            inner: Arc::new(RwLock::new(HandleState {
                snapshot: Arc::new(snapshot),
                generation: 0,
            })),
        }
    }

    /// The currently published configuration snapshot.
    #[must_use]
    pub fn current(&self) -> Arc<ConfigSnapshot> {
        let state = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&state.snapshot)
    }

    /// Publishes `snapshot` unless its applied revision and digest match the
    /// current snapshot.
    ///
    /// Returns `false` and keeps the previous snapshot when the applied
    /// revision and digest are unchanged, so a repeated push is a no-op.
    /// Returns `true` and bumps the generation after an atomic swap otherwise.
    pub fn replace(&self, snapshot: ConfigSnapshot) -> bool {
        let mut state = self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let unchanged = state.snapshot.applied_revision() == snapshot.applied_revision()
            && state.snapshot.applied_digest() == snapshot.applied_digest();
        if unchanged {
            return false;
        }
        state.snapshot = Arc::new(snapshot);
        state.generation += 1;
        true
    }

    /// How many snapshots have been published through this handle.
    #[must_use]
    pub fn generation(&self) -> u64 {
        let state = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.generation
    }

    /// The applied revision of the current snapshot.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.current().applied_revision()
    }
}
