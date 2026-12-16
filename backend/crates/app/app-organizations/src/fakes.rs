//! In-memory doubles for the ports this crate owns.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{OrganizationId, UserId};

use crate::service::ActiveOrganizationStore;

/// An `ActiveOrganizationStore` that keeps choices in memory.
///
/// Suitable for tests and as a stand-in until a database adapter backs the
/// preference; choices do not survive a restart.
#[derive(Debug, Default)]
pub struct InMemoryActiveOrganizationStore {
    active: Mutex<HashMap<UserId, OrganizationId>>,
}

impl InMemoryActiveOrganizationStore {
    fn lock(&self) -> MutexGuard<'_, HashMap<UserId, OrganizationId>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ActiveOrganizationStore for InMemoryActiveOrganizationStore {
    async fn get_active(&self, user_id: UserId) -> Result<Option<OrganizationId>, DomainError> {
        Ok(self.lock().get(&user_id).copied())
    }

    async fn set_active(
        &self,
        user_id: UserId,
        organization_id: Option<OrganizationId>,
    ) -> Result<(), DomainError> {
        let mut active = self.lock();
        match organization_id {
            Some(organization_id) => {
                active.insert(user_id, organization_id);
            }
            None => {
                active.remove(&user_id);
            }
        }
        Ok(())
    }
}
