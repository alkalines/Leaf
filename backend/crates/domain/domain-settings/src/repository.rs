//! The settings repository port and its contract suite.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use std::future::Future;
use std::sync::Arc;

use crate::branding::Branding;
use crate::panel::PanelSettings;

/// Storage for the installation's settings.
#[async_trait]
pub trait SettingsRepository: Send + Sync {
    /// Read the branding settings, creating the defaults when absent.
    async fn load_branding(&self) -> Result<Branding, DomainError>;

    /// Replace the branding settings.
    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError>;

    /// Read the runtime panel settings, creating the defaults when absent.
    async fn load_panel_settings(&self) -> Result<PanelSettings, DomainError>;

    /// Replace the runtime panel settings.
    async fn save_panel_settings(&self, settings: &PanelSettings) -> Result<(), DomainError>;
}

/// Run the [`SettingsRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn SettingsRepository>>,
{
    defaults_when_absent(build().await.as_ref()).await;
    round_trips_changes(build().await.as_ref()).await;
    round_trips_panel_settings(build().await.as_ref()).await;
}

async fn defaults_when_absent(repository: &dyn SettingsRepository) {
    let branding = repository
        .load_branding()
        .await
        .expect("defaults load or are created");

    assert_eq!(branding.site_name(), crate::branding::DEFAULT_SITE_NAME);

    let panel = repository
        .load_panel_settings()
        .await
        .expect("panel defaults load or are created");
    assert_eq!(panel, PanelSettings::default());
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

async fn round_trips_panel_settings(repository: &dyn SettingsRepository) {
    let settings = repository
        .load_panel_settings()
        .await
        .expect("the panel settings load");
    let changed = settings
        .apply(&crate::panel::PanelSettingsUpdate {
            display_units: Some(crate::panel::DisplayUnits::Decimal),
            activity_retention_days: Some(14),
            ..crate::panel::PanelSettingsUpdate::default()
        })
        .expect("a valid update");
    repository
        .save_panel_settings(&changed)
        .await
        .expect("save succeeds");

    let reloaded = repository
        .load_panel_settings()
        .await
        .expect("reload succeeds");
    assert_eq!(reloaded, changed);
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
