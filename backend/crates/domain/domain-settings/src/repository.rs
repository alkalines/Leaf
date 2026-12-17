//! The settings repository port and its contract suite.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::branding::Branding;

/// Storage for the installation's settings.
#[async_trait]
pub trait SettingsRepository: Send + Sync {
    /// Read the branding settings, creating the defaults when absent.
    async fn load_branding(&self) -> Result<Branding, DomainError>;

    /// Replace the branding settings.
    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError>;
}

/// Run the [`SettingsRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn SettingsRepository>>,
{
    defaults_when_absent(build().await.as_ref()).await;
    round_trips_changes(build().await.as_ref()).await;
}

async fn defaults_when_absent(repository: &dyn SettingsRepository) {
    let branding = repository
        .load_branding()
        .await
        .expect("defaults load or are created");

    assert_eq!(branding.site_name(), crate::branding::DEFAULT_SITE_NAME);
}

async fn round_trips_changes(repository: &dyn SettingsRepository) {
    let mut branding = repository.load_branding().await.expect("the settings load");

    branding
        .set_site_name("Renamed Panel")
        .expect("a valid name");
    branding.set_dark_enabled(false);
    repository
        .save_branding(&branding)
        .await
        .expect("save succeeds");

    let reloaded = repository.load_branding().await.expect("reload succeeds");
    assert_eq!(reloaded.site_name(), "Renamed Panel");
    assert!(!reloaded.dark_enabled());
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemorySettingsRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn SettingsRepository> =
                Arc::new(InMemorySettingsRepository::default());
            repository
        })
        .await;
    }
}
