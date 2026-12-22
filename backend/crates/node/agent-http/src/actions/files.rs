//! `instance.*` file and backup handlers over the provider file and backup
//! ports.

use std::sync::Arc;

use agent_api as api;
use agent_core::backups::{CreateBackupRequest, DeleteBackupRequest, DownloadBackupRequest};
use agent_core::files::{RootPath, check_upload_size, validate_permissions};
use agent_core::provider::ExternalId;
use serde_json::Value;

use super::{ok, parse, respond_empty};
use crate::convert::{backup_archive_to_api, backup_store_from_api, file_entry_to_api};
use crate::error::{action_error, file_error};
use crate::server::ActionServer;

fn root_path(path: &str) -> Result<RootPath, api::ActionError> {
    RootPath::parse(path).map_err(|error| file_error(&error))
}

impl ActionServer {
    async fn files_for(
        &self,
        provider_id: &str,
    ) -> Result<Arc<dyn agent_core::FileProvider>, api::ActionError> {
        self.registry
            .files_for_instance(&ExternalId::new(provider_id))
            .await
            .map_err(|error| action_error(&error))
    }

    pub(crate) async fn instance_list_files(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ListFilesRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entries = provider
            .list_files(&id, &path)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::ListFilesResponse {
            entries: entries.into_iter().map(file_entry_to_api).collect(),
        })
    }

    pub(crate) async fn instance_search_files(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::SearchFilesRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entries = provider
            .search_files(&id, &path, &request.pattern)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::SearchFilesResponse {
            entries: entries.into_iter().map(file_entry_to_api).collect(),
        })
    }

    pub(crate) async fn instance_read_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ReadFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let provider = self.files_for(&request.provider_id).await?;
        let file = provider
            .read_file(&id, &path, request.max_bytes)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::ReadFileResponse {
            content: file.content,
            entry: file_entry_to_api(file.entry),
        })
    }

    pub(crate) async fn instance_write_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::WriteFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let size = u64::try_from(request.content.len()).unwrap_or(u64::MAX);
        check_upload_size(self.upload_limit_bytes, 0, size).map_err(|error| file_error(&error))?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .write_file(&id, &path, &request.content)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_create_directory(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateDirectoryRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .create_directory(&id, &path)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_rename_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RenameFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .rename_file(&id, &source, &destination)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_copy_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CopyFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .copy_file(&id, &source, &destination)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_delete_files(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeleteFilesRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let paths = request
            .paths
            .iter()
            .map(|path| root_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let provider = self.files_for(&request.provider_id).await?;
        let deleted = provider
            .delete_files(&id, &paths)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::DeleteFilesResponse { deleted })
    }

    pub(crate) async fn instance_chmod_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ChmodFileRequest = parse(data)?;
        validate_permissions(&request.permissions).map_err(|error| file_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .chmod_file(&id, &path, &request.permissions)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_compress_files(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CompressFilesRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let destination = root_path(&request.destination)?;
        let sources = request
            .sources
            .iter()
            .map(|path| root_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .compress_files(&id, &destination, &sources, &request.format)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_decompress_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DecompressFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self.files_for(&request.provider_id).await?;
        let entries = provider
            .decompress_file(&id, &source, &destination)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::DecompressFileResponse {
            entries: entries.into_iter().map(file_entry_to_api).collect(),
        })
    }

    pub(crate) async fn instance_pull_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::PullFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let directory = root_path(&request.directory)?;
        directory
            .join(&request.filename)
            .map_err(|error| file_error(&error))?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .pull_file(
                &id,
                &request.url,
                &directory,
                &request.filename,
                &request.header,
            )
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::FileEntryResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_download_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DownloadFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let verifier = self.transfers.as_ref().ok_or_else(|| {
            api::ActionError::new(
                api::ErrorCode::Forbidden,
                "the agent has no file transfer signing key",
            )
        })?;
        verifier
            .verify_download(id.as_str(), &path, &request.token)
            .map_err(|error| file_error(&error))?;
        let provider = self.files_for(&request.provider_id).await?;
        let content = provider
            .download_file(&id, &path, &request.token)
            .await
            .map_err(|error| file_error(&error))?;
        let max = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let entry = provider
            .read_file(&id, &path, max)
            .await
            .map_err(|error| file_error(&error))?
            .entry;
        ok(&api::DownloadFileResponse {
            content,
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_upload_file(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::UploadFileRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let path = root_path(&request.path)?;
        let verifier = self.transfers.as_ref().ok_or_else(|| {
            api::ActionError::new(
                api::ErrorCode::Forbidden,
                "the agent has no file transfer signing key",
            )
        })?;
        verifier
            .verify_upload(id.as_str(), &path, &request.token)
            .map_err(|error| file_error(&error))?;
        let size = u64::try_from(request.content.len()).unwrap_or(u64::MAX);
        let limit = verifier
            .check_upload_size(request.max_bytes, size)
            .map_err(|error| file_error(&error))?;
        let provider = self.files_for(&request.provider_id).await?;
        let entry = provider
            .upload_file(&id, &path, &request.content, &request.token, limit)
            .await
            .map_err(|error| file_error(&error))?;
        ok(&api::UploadFileResponse {
            entry: file_entry_to_api(entry),
        })
    }

    pub(crate) async fn instance_create_backup(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateBackupRequest = parse(data)?;
        if request.backup_id.trim().is_empty() {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                "a backup needs an id",
            ));
        }
        if request.name.trim().is_empty() {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                "a backup needs a name",
            ));
        }
        let store = backup_store_from_api(&request.store).map_err(|error| action_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .backups_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let core_request = CreateBackupRequest {
            backup_id: request.backup_id,
            name: request.name,
            ignored_files: request.ignored_files,
            include_configuration: request.include_configuration,
            configuration: request.configuration,
            store,
        };
        self.start_backup_operation("instance.create_backup", move |sink| async move {
            let archive = provider
                .create_backup(&id, core_request, sink)
                .await
                .map_err(|error| action_error(&error))?;
            let archive = backup_archive_to_api(archive);
            serde_json::to_value(archive)
                .map_err(|error| api::ActionError::new(api::ErrorCode::Internal, error.to_string()))
        })
    }

    pub(crate) async fn instance_delete_backup(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeleteBackupRequest = parse(data)?;
        if request.backup_id.trim().is_empty() {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                "a backup needs an id",
            ));
        }
        let store = backup_store_from_api(&request.store).map_err(|error| action_error(&error))?;
        store
            .require_location()
            .map_err(|error| action_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .backups_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .delete_backup(
                    &id,
                    DeleteBackupRequest {
                        backup_id: request.backup_id,
                        store,
                    },
                )
                .await,
        )
    }

    pub(crate) async fn instance_download_backup(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DownloadBackupRequest = parse(data)?;
        if request.backup_id.trim().is_empty() {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                "a backup needs an id",
            ));
        }
        let store = backup_store_from_api(&request.store).map_err(|error| action_error(&error))?;
        store
            .require_location()
            .map_err(|error| action_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .backups_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let content = provider
            .download_backup(
                &id,
                DownloadBackupRequest {
                    backup_id: request.backup_id,
                    store,
                },
            )
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::DownloadBackupResponse { content })
    }
}
