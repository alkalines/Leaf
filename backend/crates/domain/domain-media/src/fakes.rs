//! In-memory doubles for the media repository ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::distribution::Distribution;
use crate::group::MediaGroup;
use crate::ids::{DistributionId, IsoId, MediaGroupId, TemplateId};
use crate::iso::Iso;
use crate::ports::{
    DistributionRepository, IsoRepository, MediaGroupRepository, TemplateRepository,
};
use crate::template::Template;

/// A [`TemplateRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryTemplateRepository {
    templates: Mutex<Vec<Template>>,
}

impl InMemoryTemplateRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<Template>> {
        self.templates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl TemplateRepository for InMemoryTemplateRepository {
    async fn create(&self, template: &Template) -> Result<(), DomainError> {
        let mut templates = self.lock();
        if templates.iter().any(|stored| stored.id() == template.id()) {
            return Err(DomainError::conflict("template already exists"));
        }
        templates.push(template.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: TemplateId) -> Result<Option<Template>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|template| template.id() == id)
            .cloned())
    }

    async fn update(&self, template: &Template) -> Result<(), DomainError> {
        let mut templates = self.lock();
        let stored = templates
            .iter_mut()
            .find(|stored| stored.id() == template.id())
            .ok_or_else(|| DomainError::not_found("template"))?;
        *stored = template.clone();
        Ok(())
    }

    async fn delete(&self, id: TemplateId) -> Result<(), DomainError> {
        self.lock().retain(|template| template.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Template>, DomainError> {
        Ok(self.lock().clone())
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Template>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|template| template.name() == name)
            .cloned())
    }

    async fn list_by_distribution(&self, distribution: &str) -> Result<Vec<Template>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|template| template.distribution() == distribution)
            .cloned()
            .collect())
    }

    async fn list_available_on(&self, node: NodeId) -> Result<Vec<Template>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|template| template.is_available_on(node))
            .cloned()
            .collect())
    }
}

/// An [`IsoRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryIsoRepository {
    isos: Mutex<Vec<Iso>>,
}

impl InMemoryIsoRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<Iso>> {
        self.isos.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl IsoRepository for InMemoryIsoRepository {
    async fn create(&self, iso: &Iso) -> Result<(), DomainError> {
        let mut isos = self.lock();
        if isos.iter().any(|stored| stored.id() == iso.id()) {
            return Err(DomainError::conflict("iso already exists"));
        }
        isos.push(iso.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: IsoId) -> Result<Option<Iso>, DomainError> {
        Ok(self.lock().iter().find(|iso| iso.id() == id).cloned())
    }

    async fn update(&self, iso: &Iso) -> Result<(), DomainError> {
        let mut isos = self.lock();
        let stored = isos
            .iter_mut()
            .find(|stored| stored.id() == iso.id())
            .ok_or_else(|| DomainError::not_found("iso"))?;
        *stored = iso.clone();
        Ok(())
    }

    async fn delete(&self, id: IsoId) -> Result<(), DomainError> {
        self.lock().retain(|iso| iso.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Iso>, DomainError> {
        Ok(self.lock().clone())
    }
}

/// A [`MediaGroupRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryMediaGroupRepository {
    groups: Mutex<Vec<MediaGroup>>,
}

impl InMemoryMediaGroupRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<MediaGroup>> {
        self.groups.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl MediaGroupRepository for InMemoryMediaGroupRepository {
    async fn create(&self, group: &MediaGroup) -> Result<(), DomainError> {
        let mut groups = self.lock();
        if groups.iter().any(|stored| stored.id() == group.id()) {
            return Err(DomainError::conflict("media group already exists"));
        }
        groups.push(group.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: MediaGroupId) -> Result<Option<MediaGroup>, DomainError> {
        Ok(self.lock().iter().find(|group| group.id() == id).cloned())
    }

    async fn update(&self, group: &MediaGroup) -> Result<(), DomainError> {
        let mut groups = self.lock();
        let stored = groups
            .iter_mut()
            .find(|stored| stored.id() == group.id())
            .ok_or_else(|| DomainError::not_found("media group"))?;
        *stored = group.clone();
        Ok(())
    }

    async fn delete(&self, id: MediaGroupId) -> Result<(), DomainError> {
        self.lock().retain(|group| group.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<MediaGroup>, DomainError> {
        Ok(self.lock().clone())
    }
}

/// A [`DistributionRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDistributionRepository {
    distributions: Mutex<Vec<Distribution>>,
}

impl InMemoryDistributionRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<Distribution>> {
        self.distributions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl DistributionRepository for InMemoryDistributionRepository {
    async fn create(&self, distribution: &Distribution) -> Result<(), DomainError> {
        let mut distributions = self.lock();
        if distributions
            .iter()
            .any(|stored| stored.id() == distribution.id())
        {
            return Err(DomainError::conflict("distribution already exists"));
        }
        distributions.push(distribution.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: DistributionId) -> Result<Option<Distribution>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|distribution| distribution.id() == id)
            .cloned())
    }

    async fn update(&self, distribution: &Distribution) -> Result<(), DomainError> {
        let mut distributions = self.lock();
        let stored = distributions
            .iter_mut()
            .find(|stored| stored.id() == distribution.id())
            .ok_or_else(|| DomainError::not_found("distribution"))?;
        *stored = distribution.clone();
        Ok(())
    }

    async fn delete(&self, id: DistributionId) -> Result<(), DomainError> {
        self.lock().retain(|distribution| distribution.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Distribution>, DomainError> {
        Ok(self.lock().clone())
    }
}
