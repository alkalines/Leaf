//! The provider registry: which provider serves which instance kind.
//!
//! Dispatch lives here and nowhere else. Adding a provider is registering it;
//! the service layer asks the registry and never branches on kind.

use std::collections::BTreeMap;
use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::kind::InstanceKind;
use crate::provider::InstanceProvider;

/// The providers an agent has, indexed by the kinds they serve.
#[derive(Default)]
pub struct ProviderRegistry {
    providers: BTreeMap<InstanceKind, Arc<dyn InstanceProvider>>,
}

impl ProviderRegistry {
    /// An empty registry; every kind is unsupported until a provider is added.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a provider for every kind it declares.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a kind already has a provider: two
    /// providers for one kind would make dispatch depend on registration order.
    pub fn register<P>(&mut self, provider: Arc<P>) -> Result<(), DomainError>
    where
        P: InstanceProvider + 'static,
    {
        let kinds = provider.kinds().to_vec();

        for kind in &kinds {
            if self.providers.contains_key(kind) {
                return Err(DomainError::conflict(format!(
                    "kind {kind} already has a provider"
                )));
            }
        }

        let provider: Arc<dyn InstanceProvider> = provider;
        for kind in kinds {
            self.providers.insert(kind, Arc::clone(&provider));
        }

        Ok(())
    }

    /// The provider serving a kind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] naming the kind when no provider
    /// serves it.
    pub fn for_kind(&self, kind: InstanceKind) -> Result<Arc<dyn InstanceProvider>, DomainError> {
        self.providers
            .get(&kind)
            .cloned()
            .ok_or_else(|| DomainError::validation("kind", format!("no provider serves {kind}")))
    }

    /// Every kind some provider serves, in declaration order.
    #[must_use]
    pub fn kinds(&self) -> Vec<InstanceKind> {
        self.providers.keys().copied().collect()
    }

    /// The provider that owns an instance, found by asking each registered
    /// provider in turn.
    ///
    /// The protocol identifies instances by the provider's own id, not by kind,
    /// so a call that only carries that id resolves its provider here. With at
    /// most one provider per kind the probe is a handful of map lookups.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id.
    pub async fn for_instance(
        &self,
        id: &crate::provider::ExternalId,
    ) -> Result<Arc<dyn InstanceProvider>, DomainError> {
        let mut providers: Vec<&Arc<dyn InstanceProvider>> = self.providers.values().collect();
        providers.dedup_by(|left, right| Arc::ptr_eq(left, right));

        for provider in providers {
            if provider.status(id).await.is_ok() {
                return Ok(Arc::clone(provider));
            }
        }

        Err(DomainError::not_found("instance"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeProvider;

    #[test]
    fn dispatches_to_the_provider_that_serves_the_kind() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Game])))
            .expect("a free kind");

        let provider = registry
            .for_kind(InstanceKind::Game)
            .expect("the game provider");

        assert_eq!(provider.kinds(), &[InstanceKind::Game]);
    }

    #[test]
    fn rejects_a_kind_no_provider_serves() {
        let registry = ProviderRegistry::new();

        let Err(error) = registry.for_kind(InstanceKind::Vm) else {
            panic!("an empty registry serves nothing");
        };

        assert!(error.to_string().contains("vm"), "{error}");
    }

    #[test]
    fn one_provider_serves_every_kind_it_declares() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[
                InstanceKind::Vm,
                InstanceKind::Container,
            ])))
            .expect("free kinds");

        assert!(registry.for_kind(InstanceKind::Vm).is_ok());
        assert!(registry.for_kind(InstanceKind::Container).is_ok());
        assert!(registry.for_kind(InstanceKind::Game).is_err());
        assert_eq!(
            registry.kinds(),
            [InstanceKind::Vm, InstanceKind::Container]
        );
    }

    #[test]
    fn two_providers_for_one_kind_are_refused() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
            .expect("a free kind");

        let error = registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
            .expect_err("the kind is taken");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }
}
