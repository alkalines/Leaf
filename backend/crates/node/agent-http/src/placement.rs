//! Game-server data-directory placement: a real directory under the chosen
//! storage location and a symlink at the Wings server path.

use std::path::PathBuf;

use agent_api as api;
use agent_core::location::create_directory_location;
use leaf_kernel::error::DomainError;

use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    /// Place a game server's data directory on `location`.
    ///
    /// # Errors
    ///
    /// Returns the refusal when the node is not configured, the location is
    /// missing or not a directory, or the server is already placed elsewhere.
    pub(crate) fn place_game_data(
        &self,
        provider_id: &str,
        location_name: &str,
    ) -> Result<(), api::ActionError> {
        validate_provider_id(provider_id).map_err(|error| action_error(&error))?;
        let config = {
            let stored = self
                .node_config
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            stored.clone()
        }
        .ok_or_else(|| action_error(&DomainError::unavailable("the node is not configured")))?;

        let location = config
            .storage_locations
            .iter()
            .find(|location| location.name == location_name)
            .ok_or_else(|| action_error(&DomainError::not_found("storage location")))?;
        if location.kind != api::LocationKind::Directory {
            return Err(action_error(&DomainError::validation(
                "location",
                "a game data directory needs a directory location",
            )));
        }
        let path = location.path.as_deref().ok_or_else(|| {
            action_error(&DomainError::validation(
                "path",
                "a directory location requires a path",
            ))
        })?;
        let directory = create_directory_location(path, &config.allowed_storage_parents)
            .map_err(|error| action_error(&error))?;
        let real_directory = directory.path.join(provider_id);
        let wings_root = PathBuf::from(&config.data_roots.volumes);
        std::fs::create_dir_all(&wings_root).map_err(|error| {
            action_error(&DomainError::unavailable(format!(
                "cannot create the Wings data root `{}`: {error}",
                wings_root.display()
            )))
        })?;
        let link = wings_root.join(provider_id);
        let create_real = |real: &std::path::Path| -> Result<(), api::ActionError> {
            std::fs::create_dir_all(real).map_err(|error| {
                action_error(&DomainError::unavailable(format!(
                    "cannot create the game data directory `{}`: {error}",
                    real.display()
                )))
            })
        };
        match std::fs::symlink_metadata(&link) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = std::fs::read_link(&link).map_err(|error| {
                    action_error(&DomainError::unavailable(format!(
                        "cannot read the server data symlink `{}`: {error}",
                        link.display()
                    )))
                })?;
                if target == real_directory {
                    create_real(&real_directory)?;
                    Ok(())
                } else {
                    Err(action_error(&DomainError::conflict(format!(
                        "the server data directory is already placed at `{}`; moving it requires a migration",
                        target.display()
                    ))))
                }
            }
            Ok(_) => Err(action_error(&DomainError::conflict(format!(
                "`{}` already exists and is not a symlink",
                link.display()
            )))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                create_real(&real_directory)?;
                std::os::unix::fs::symlink(&real_directory, &link).map_err(|error| {
                    action_error(&DomainError::unavailable(format!(
                        "cannot link `{}` to `{}`: {error}",
                        link.display(),
                        real_directory.display()
                    )))
                })
            }
            Err(error) => Err(action_error(&DomainError::unavailable(format!(
                "cannot inspect `{}`: {error}",
                link.display()
            )))),
        }
    }
}

fn validate_provider_id(provider_id: &str) -> Result<(), DomainError> {
    if provider_id.is_empty()
        || provider_id == "."
        || provider_id == ".."
        || provider_id.contains('/')
        || provider_id.contains('\0')
    {
        return Err(DomainError::validation(
            "provider_id",
            "must be a single path segment",
        ));
    }
    Ok(())
}
