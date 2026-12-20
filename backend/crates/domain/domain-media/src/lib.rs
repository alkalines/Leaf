//! Media: OS templates, ISOs, media groups, and distributions.

pub mod architecture;
pub mod distribution;
pub mod group;
pub mod ids;
pub mod iso;
pub mod ports;
pub mod template;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use architecture::{Architecture, MediaSource, MediaStatus, TemplateFormat};
pub use distribution::Distribution;
pub use group::MediaGroup;
pub use ids::{DistributionId, IsoId, MediaGroupId, TemplateId};
pub use iso::Iso;
pub use ports::{DistributionRepository, IsoRepository, MediaGroupRepository, TemplateRepository};
pub use template::{Template, TemplateKind, TemplateSummary};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryDistributionRepository, InMemoryIsoRepository, InMemoryMediaGroupRepository,
        InMemoryTemplateRepository,
    };
    use super::ports::{
        DistributionRepository, IsoRepository, MediaGroupRepository, TemplateRepository,
        run_distribution_contract, run_iso_contract, run_media_group_contract,
        run_template_contract,
    };

    #[tokio::test]
    async fn in_memory_template_repository_honours_the_contract() {
        run_template_contract(|| {
            Arc::new(InMemoryTemplateRepository::default()) as Arc<dyn TemplateRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_iso_repository_honours_the_contract() {
        run_iso_contract(|| Arc::new(InMemoryIsoRepository::default()) as Arc<dyn IsoRepository>)
            .await;
    }

    #[tokio::test]
    async fn in_memory_media_group_repository_honours_the_contract() {
        run_media_group_contract(|| {
            Arc::new(InMemoryMediaGroupRepository::default()) as Arc<dyn MediaGroupRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_distribution_repository_honours_the_contract() {
        run_distribution_contract(|| {
            Arc::new(InMemoryDistributionRepository::default()) as Arc<dyn DistributionRepository>
        })
        .await;
    }
}
