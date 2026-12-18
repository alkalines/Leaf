//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::Mutex;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::branding::Branding;
use crate::panel::PanelSettings;
use crate::repository::SettingsRepository;

/// A [`SettingsRepository`] that keeps the settings in memory.
#[derive(Debug, Default)]
pub struct InMemorySettingsRepository {
    branding: Mutex<Option<Branding>>,
    panel: Mutex<Option<PanelSettings>>,
}

#[async_trait]
impl SettingsRepository for InMemorySettingsRepository {
    async fn load_branding(&self) -> Result<Branding, DomainError> {
        let mut stored = self
            .branding
            .lock()
            .expect("the settings lock is not poisoned");

        if stored.is_none() {
            *stored = Some(Branding::default());
        }

        Ok(stored.clone().expect("just stored the defaults"))
    }

    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError> {
        *self
            .branding
            .lock()
            .expect("the settings lock is not poisoned") = Some(branding.clone());
        Ok(())
    }

    async fn load_panel_settings(&self) -> Result<PanelSettings, DomainError> {
        let mut stored = self
            .panel
            .lock()
            .expect("the panel settings lock is not poisoned");

        if stored.is_none() {
            *stored = Some(PanelSettings::default());
        }

        Ok(stored.clone().expect("just stored the defaults"))
    }

    async fn save_panel_settings(&self, settings: &PanelSettings) -> Result<(), DomainError> {
        *self
            .panel
            .lock()
            .expect("the panel settings lock is not poisoned") = Some(settings.clone());
        Ok(())
    }
}
