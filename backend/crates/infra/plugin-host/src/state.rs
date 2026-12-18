//! Persisted extension state and discovery from the managed directory.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ExtensionError;
use crate::host::HostConfig;
use crate::manifest::{ExtensionId, Manifest};
use crate::status::{Extension, ExtensionStatus};

/// State file kept in the extensions directory.
const STATE_FILE: &str = "state.json";

/// Persisted per-extension state that survives host restarts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct PersistedState {
    /// Saved state keyed by extension identifier.
    #[serde(default)]
    pub extensions: BTreeMap<String, PersistedExtension>,
}

/// Persisted enabled flag, load order, and saved settings for one extension.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct PersistedExtension {
    /// Whether the extension is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Administrator-selected load order overriding the manifest hint.
    #[serde(default)]
    pub load_order: Option<i64>,
    /// Settings values saved by an administrator.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

/// Read persisted state; a missing or malformed file yields defaults so the
/// panel still starts.
pub(crate) fn load_state(root: &Path) -> PersistedState {
    let path = root.join(STATE_FILE);
    let Ok(bytes) = fs::read(&path) else {
        return PersistedState::default();
    };
    match serde_json::from_slice(&bytes) {
        Ok(state) => state,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "ignoring malformed extension state");
            PersistedState::default()
        }
    }
}

/// Write persisted state atomically through a temporary sibling file.
pub(crate) fn save_state(root: &Path, state: &PersistedState) -> Result<(), ExtensionError> {
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|error| ExtensionError::Io(format!("serialize extension state: {error}")))?;
    write_atomic(&root.join(STATE_FILE), &bytes)
}

/// Replace `path` with `bytes` through a temporary file in the same directory.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ExtensionError> {
    let parent = path
        .parent()
        .ok_or_else(|| ExtensionError::Io(format!("path `{}` has no parent", path.display())))?;
    let temporary = parent.join(format!(".tmp-{}", Uuid::new_v4()));
    fs::write(&temporary, bytes)
        .map_err(|error| ExtensionError::Io(format!("write `{}`: {error}", temporary.display())))?;
    if let Err(first) = fs::rename(&temporary, path) {
        if path.exists() {
            fs::remove_file(path).map_err(|error| {
                ExtensionError::Io(format!("replace `{}`: {error}", path.display()))
            })?;
            fs::rename(&temporary, path).map_err(|error| {
                let _ = fs::remove_file(&temporary);
                ExtensionError::Io(format!("replace `{}`: {first}; {error}", path.display()))
            })
        } else {
            let _ = fs::remove_file(&temporary);
            Err(ExtensionError::Io(format!(
                "replace `{}`: {first}",
                path.display()
            )))
        }
    } else {
        Ok(())
    }
}

/// Snapshot the in-memory extensions into the persisted state shape.
pub(crate) fn snapshot_state(extensions: &BTreeMap<ExtensionId, Extension>) -> PersistedState {
    let mut persisted = PersistedState::default();
    for (id, extension) in extensions {
        let defaults = extension
            .manifest
            .as_ref()
            .map_or_default(Manifest::settings_defaults);
        let saved_settings = extension
            .settings
            .iter()
            .filter(|(key, value)| defaults.get(*key) != Some(*value))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        persisted.extensions.insert(
            id.to_string(),
            PersistedExtension {
                enabled: extension.enabled,
                load_order: Some(extension.load_order),
                settings: saved_settings,
            },
        );
    }
    persisted
}

/// Scan the managed extensions directory into extension records.
pub(crate) fn discover(
    root: &Path,
    config: &HostConfig,
    persisted: &PersistedState,
) -> BTreeMap<ExtensionId, Extension> {
    let mut discovered = BTreeMap::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(path = %root.display(), %error, "cannot list extensions directory");
            return discovered;
        }
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(id) = ExtensionId::parse(&name) else {
            tracing::debug!(directory = %name, "skipping directory that is not an extension identifier");
            continue;
        };
        let directory = entry.path();
        let saved = persisted.extensions.get(id.as_str());
        let readme = read_readme(&directory, config.limits.max_readme_bytes);
        let saved_order = saved.and_then(|state| state.load_order);
        let saved_enabled = saved.is_some_and(|state| state.enabled);

        let manifest = fs::read(directory.join("manifest.json"))
            .map_err(|error| ExtensionError::Validation(format!("manifest.json: {error}")))
            .and_then(|bytes| Manifest::from_json(&bytes));

        let record = match manifest {
            Err(error) => failed_record(
                id,
                ExtensionStatus::Errored {
                    message: error.to_string(),
                },
                saved_order.unwrap_or(0),
                readme,
            ),
            Ok(manifest) if manifest.id != id => failed_record(
                id.clone(),
                ExtensionStatus::Errored {
                    message: format!(
                        "manifest identifier `{}` does not match directory `{id}`",
                        manifest.id
                    ),
                },
                saved_order.unwrap_or(manifest.load_order),
                readme,
            ),
            Ok(manifest) => {
                let load_order = saved_order.unwrap_or(manifest.load_order);
                let settings = effective_settings(&manifest, saved.map(|state| &state.settings));
                let mut enabled = saved_enabled && !config.safe_mode;
                let status = if let Some(message) =
                    manifest.incompatibility(&config.panel_version, &config.api_version)
                {
                    enabled = false;
                    ExtensionStatus::Incompatible { message }
                } else if enabled {
                    ExtensionStatus::Enabled
                } else {
                    ExtensionStatus::Disabled
                };
                Extension {
                    id,
                    manifest: Some(manifest),
                    status,
                    enabled,
                    load_order,
                    settings,
                    readme,
                    update_available: None,
                }
            }
        };
        discovered.insert(record.id.clone(), record);
    }
    discovered
}

fn failed_record(
    id: ExtensionId,
    status: ExtensionStatus,
    load_order: i64,
    readme: Option<String>,
) -> Extension {
    Extension {
        id,
        manifest: None,
        status,
        enabled: false,
        load_order,
        settings: BTreeMap::new(),
        readme,
        update_available: None,
    }
}

/// Overlay saved values onto the manifest defaults, keeping only keys the
/// manifest still declares.
pub(crate) fn effective_settings(
    manifest: &Manifest,
    saved: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut settings = manifest.settings_defaults();
    if let Some(saved) = saved {
        for (key, value) in saved {
            if manifest.declares_setting(key) {
                settings.insert(key.clone(), value.clone());
            }
        }
    }
    settings
}

/// Read `README.md` from an extension directory, bounded by `max_bytes`.
pub(crate) fn read_readme(directory: &Path, max_bytes: usize) -> Option<String> {
    let bytes = fs::read(directory.join("README.md")).ok()?;
    let truncated = bytes.len() > max_bytes;
    let slice = if truncated {
        &bytes[..max_bytes]
    } else {
        &bytes
    };
    Some(String::from_utf8_lossy(slice).into_owned())
}
