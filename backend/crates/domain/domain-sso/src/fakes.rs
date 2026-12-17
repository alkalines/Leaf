//! In-memory doubles for the ports this crate owns, behind the fakes feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId, PasskeyId, UserId};

use crate::email_change::EmailChangeRecord;
use crate::identity::LinkedIdentity;
use crate::passkey::PasskeyCredential;
use crate::provider::IdentityProvider;
use crate::repository::{
    EmailChangeRepository, IdentityProviderRepository, LinkedIdentityRepository, PasskeyRepository,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An `IdentityProviderRepository` that keeps configurations in memory.
#[derive(Debug, Default)]
pub struct InMemoryIdentityProviderRepository {
    providers: Mutex<Vec<IdentityProvider>>,
}

#[async_trait]
impl IdentityProviderRepository for InMemoryIdentityProviderRepository {
    async fn create(&self, provider: &IdentityProvider) -> Result<(), DomainError> {
        lock(&self.providers).push(provider.clone());
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: IdentityProviderId,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        Ok(lock(&self.providers)
            .iter()
            .find(|provider| provider.id() == id)
            .cloned())
    }

    async fn find_by_provider_id(
        &self,
        provider_id: &str,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        let providers = lock(&self.providers);
        let first = providers
            .iter()
            .find(|provider| provider.provider_id() == provider_id && provider.enabled());
        let found = first.or_else(|| {
            providers
                .iter()
                .find(|provider| provider.provider_id() == provider_id)
        });
        Ok(found.cloned())
    }

    async fn update(&self, provider: &IdentityProvider) -> Result<(), DomainError> {
        let mut providers = lock(&self.providers);
        let stored = providers
            .iter_mut()
            .find(|stored| stored.id() == provider.id())
            .ok_or_else(|| DomainError::not_found("identity provider"))?;
        *stored = provider.clone();
        Ok(())
    }

    async fn delete(&self, id: IdentityProviderId) -> Result<(), DomainError> {
        lock(&self.providers).retain(|provider| provider.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        Ok(lock(&self.providers).clone())
    }

    async fn list_enabled(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        Ok(lock(&self.providers)
            .iter()
            .filter(|provider| provider.enabled())
            .cloned()
            .collect())
    }

    async fn find_enabled_for_organization(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        Ok(lock(&self.providers)
            .iter()
            .find(|provider| {
                provider.enabled() && provider.organization_id() == Some(organization_id)
            })
            .cloned())
    }
}

/// A `LinkedIdentityRepository` that keeps links in memory.
#[derive(Debug, Default)]
pub struct InMemoryLinkedIdentityRepository {
    identities: Mutex<Vec<LinkedIdentity>>,
}

#[async_trait]
impl LinkedIdentityRepository for InMemoryLinkedIdentityRepository {
    async fn create(&self, identity: &LinkedIdentity) -> Result<(), DomainError> {
        let mut identities = lock(&self.identities);
        if identities
            .iter()
            .any(|stored| stored.subject() == identity.subject())
        {
            return Err(DomainError::conflict("identity already linked"));
        }
        identities.push(identity.clone());
        Ok(())
    }

    async fn find_by_subject(&self, subject: &str) -> Result<Option<LinkedIdentity>, DomainError> {
        Ok(lock(&self.identities)
            .iter()
            .find(|identity| identity.subject() == subject)
            .cloned())
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<LinkedIdentity>, DomainError> {
        Ok(lock(&self.identities)
            .iter()
            .filter(|identity| identity.user_id() == user_id)
            .cloned()
            .collect())
    }

    async fn delete_by_subject(&self, subject: &str) -> Result<bool, DomainError> {
        let mut identities = lock(&self.identities);
        let before = identities.len();
        identities.retain(|identity| identity.subject() != subject);
        Ok(identities.len() != before)
    }
}

/// A `PasskeyRepository` that keeps credentials in memory.
#[derive(Debug, Default)]
pub struct InMemoryPasskeyRepository {
    passkeys: Mutex<Vec<PasskeyCredential>>,
}

#[async_trait]
impl PasskeyRepository for InMemoryPasskeyRepository {
    async fn create(&self, passkey: &PasskeyCredential) -> Result<(), DomainError> {
        let mut passkeys = lock(&self.passkeys);
        if passkeys
            .iter()
            .any(|stored| stored.credential() == passkey.credential())
        {
            return Err(DomainError::conflict("passkey already registered"));
        }
        passkeys.push(passkey.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: PasskeyId) -> Result<Option<PasskeyCredential>, DomainError> {
        Ok(lock(&self.passkeys)
            .iter()
            .find(|passkey| passkey.id() == id)
            .cloned())
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<PasskeyCredential>, DomainError> {
        Ok(lock(&self.passkeys)
            .iter()
            .filter(|passkey| passkey.user_id() == user_id)
            .cloned()
            .collect())
    }

    async fn update(&self, passkey: &PasskeyCredential) -> Result<(), DomainError> {
        let mut passkeys = lock(&self.passkeys);
        let stored = passkeys
            .iter_mut()
            .find(|stored| stored.id() == passkey.id())
            .ok_or_else(|| DomainError::not_found("passkey"))?;
        *stored = passkey.clone();
        Ok(())
    }

    async fn delete(&self, id: PasskeyId) -> Result<bool, DomainError> {
        let mut passkeys = lock(&self.passkeys);
        let before = passkeys.len();
        passkeys.retain(|passkey| passkey.id() != id);
        Ok(passkeys.len() != before)
    }
}

/// An `EmailChangeRepository` that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryEmailChangeRepository {
    records: Mutex<Vec<EmailChangeRecord>>,
}

#[async_trait]
impl EmailChangeRepository for InMemoryEmailChangeRepository {
    async fn record(&self, record: &EmailChangeRecord) -> Result<(), DomainError> {
        lock(&self.records).push(record.clone());
        Ok(())
    }

    async fn list_for_user(&self, user_id: UserId) -> Result<Vec<EmailChangeRecord>, DomainError> {
        let mut records: Vec<EmailChangeRecord> = lock(&self.records)
            .iter()
            .filter(|record| record.user_id() == user_id)
            .cloned()
            .collect();
        records.sort_by_key(|record| std::cmp::Reverse(record.changed_at()));
        Ok(records)
    }

    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError> {
        let count = lock(&self.records)
            .iter()
            .filter(|record| record.user_id() == user_id && record.changed_at() >= since)
            .count();
        Ok(u64::try_from(count).unwrap_or_default())
    }
}
