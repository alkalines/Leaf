//! In-memory doubles for the egg repository ports, behind the `fakes` feature.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

use crate::egg::Egg;
use crate::ports::{EggRepository, EggUsage, EggVariableRepository};
use crate::variable::EggVariable;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An [`EggRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggRepository {
    eggs: Mutex<Vec<Egg>>,
}

#[async_trait]
impl EggRepository for InMemoryEggRepository {
    async fn create(&self, egg: &Egg) -> Result<(), DomainError> {
        let mut eggs = lock(&self.eggs);
        if eggs.iter().any(|stored| stored.id() == egg.id()) {
            return Err(DomainError::conflict("egg already exists"));
        }
        if eggs
            .iter()
            .any(|stored| stored.identifier() == egg.identifier())
        {
            return Err(DomainError::conflict("egg identifier already exists"));
        }
        eggs.push(egg.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: EggId) -> Result<Option<Egg>, DomainError> {
        Ok(lock(&self.eggs).iter().find(|egg| egg.id() == id).cloned())
    }

    async fn find_by_identifier(&self, identifier: &str) -> Result<Option<Egg>, DomainError> {
        Ok(lock(&self.eggs)
            .iter()
            .find(|egg| egg.identifier() == identifier)
            .cloned())
    }

    async fn update(&self, egg: &Egg) -> Result<(), DomainError> {
        let mut eggs = lock(&self.eggs);
        let stored = eggs
            .iter_mut()
            .find(|stored| stored.id() == egg.id())
            .ok_or_else(|| DomainError::not_found("egg"))?;
        *stored = egg.clone();
        Ok(())
    }

    async fn delete(&self, id: EggId) -> Result<(), DomainError> {
        lock(&self.eggs).retain(|egg| egg.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Egg>, DomainError> {
        Ok(lock(&self.eggs).clone())
    }
}

/// An [`EggVariableRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggVariableRepository {
    variables: Mutex<Vec<EggVariable>>,
}

#[async_trait]
impl EggVariableRepository for InMemoryEggVariableRepository {
    async fn create(&self, variable: &EggVariable) -> Result<(), DomainError> {
        let mut variables = lock(&self.variables);
        if variables.iter().any(|stored| stored.id() == variable.id()) {
            return Err(DomainError::conflict("variable already exists"));
        }
        variables.push(variable.clone());
        Ok(())
    }

    async fn find_by_id(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<Option<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .find(|variable| variable.egg_id() == egg_id && variable.id() == id)
            .cloned())
    }

    async fn find_by_env(
        &self,
        egg_id: EggId,
        env_variable: &str,
    ) -> Result<Option<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .find(|variable| variable.egg_id() == egg_id && variable.env_variable() == env_variable)
            .cloned())
    }

    async fn update(&self, variable: &EggVariable) -> Result<(), DomainError> {
        let mut variables = lock(&self.variables);
        let stored = variables
            .iter_mut()
            .find(|stored| stored.egg_id() == variable.egg_id() && stored.id() == variable.id())
            .ok_or_else(|| DomainError::not_found("variable"))?;
        *stored = variable.clone();
        Ok(())
    }

    async fn delete(&self, egg_id: EggId, id: EggVariableId) -> Result<(), DomainError> {
        lock(&self.variables)
            .retain(|variable| !(variable.egg_id() == egg_id && variable.id() == id));
        Ok(())
    }

    async fn delete_by_egg(&self, egg_id: EggId) -> Result<(), DomainError> {
        lock(&self.variables).retain(|variable| variable.egg_id() != egg_id);
        Ok(())
    }

    async fn list_by_egg(&self, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .filter(|variable| variable.egg_id() == egg_id)
            .cloned()
            .collect())
    }
}

/// An [`EggUsage`] double whose server counts a test sets directly.
#[derive(Debug, Default)]
pub struct InMemoryEggUsage {
    counts: Mutex<HashMap<EggId, u64>>,
}

impl InMemoryEggUsage {
    /// Record how many servers use an egg.
    pub fn set_servers(&self, egg_id: EggId, count: u64) {
        lock(&self.counts).insert(egg_id, count);
    }
}

#[async_trait]
impl EggUsage for InMemoryEggUsage {
    async fn servers_using(&self, egg_id: EggId) -> Result<u64, DomainError> {
        Ok(lock(&self.counts).get(&egg_id).copied().unwrap_or(0))
    }
}
