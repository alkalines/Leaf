//! Media: OS templates, ISOs, and media groups.

pub mod architecture;
pub mod group;
pub mod ids;
pub mod iso;
pub mod ports;
pub mod template;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use architecture::{Architecture, MediaSource, MediaStatus, TemplateFormat};
pub use group::MediaGroup;
pub use ids::{IsoId, MediaGroupId, TemplateId};
pub use iso::Iso;
pub use ports::{IsoRepository, MediaGroupRepository, TemplateRepository};
pub use template::{Template, TemplateDownloadMode, TemplateKind, TemplateSummary};

/// Shared non-blank check for media fields.
pub(crate) fn require_non_blank(
    field: &'static str,
    value: &str,
) -> Result<(), leaf_kernel::error::DomainError> {
    if value.trim().is_empty() {
        return Err(leaf_kernel::error::DomainError::validation(field, "blank"));
    }

    Ok(())
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryIsoRepository, InMemoryMediaGroupRepository, InMemoryTemplateRepository,
    };
    use super::ports::{
        IsoRepository, MediaGroupRepository, TemplateRepository, run_iso_contract,
        run_media_group_contract, run_template_contract,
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
}
