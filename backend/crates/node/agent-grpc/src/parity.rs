//! Parity RPC handlers on [`NodeAgentService`]: media, storage, lifecycle,
//! network, VNC and passthrough operations.
//!
//! Each handler resolves the provider through the registry, maps the wire
//! message into `agent-core` values, forwards the call and maps the answer
//! back. Unsupported operations arrive as [`leaf_kernel::error::DomainError::Unsupported`]
//! and leave as `UNIMPLEMENTED` so the panel surfaces a `422`.

use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::pin::Pin;

use agent_core::CapabilityOperation;
use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallState as CoreInstanceFirewallState,
    InstanceFirewallTarget, Ipv6Prefix,
};
use agent_core::lifecycle::{
    CloneRequest, MigrateDiskRequest, MigrateRequest, RebuildRequest, ResizeRequest,
};
use agent_core::media::{MediaDownload, MediaKind};
use agent_core::network::{FirewallRuleSpec, VpcSubnetConfig, VpcTunnelConfig};
use agent_core::provider::{ExternalId, ProgressSink};
use agent_core::transfer::{ExportRequest, ImportRequest};
use futures::Stream;
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::mapping::{
    backup_completed_to_proto, backup_store_from_proto, failure_message, file_entry_to_proto,
    instance_configuration_from_proto, instance_ref_from_proto, kind_from_proto,
    kind_to_proto as instance_kind_to_proto, optional_kind_from_proto, status_from_error,
    status_from_file_error,
};
use crate::operations::MutationRecorder;
use crate::service::NodeAgentService;
use agent_core::backups::{
    BackupProgressSink, CreateBackupRequest, DeleteBackupRequest, DownloadBackupRequest,
    RestoreBackupRequest as CoreRestoreBackupRequest,
};
use agent_core::files::{RootPath, check_upload_size, validate_permissions};
use agent_core::grants::{FILE_DOWNLOAD_ACTION, FILE_UPLOAD_ACTION};
use leaf_kernel::grants::GrantInstance;

/// A progress stream shared by the parity operations.
pub type ProgressStream =
    Pin<Box<dyn Stream<Item = Result<v1::ProvisionProgress, tonic::Status>> + Send>>;

/// The progress stream a backup creation reports.
pub type BackupStream =
    Pin<Box<dyn Stream<Item = Result<v1::BackupProgress, tonic::Status>> + Send>>;

/// The progress stream a transfer run reports.
pub type TransferStream =
    Pin<Box<dyn Stream<Item = Result<v1::TransferProgress, tonic::Status>> + Send>>;

impl NodeAgentService {
    /// Run a progress-reporting operation in the background and stream it.
    pub(crate) fn spawn_progress<F, Fut>(recorder: MutationRecorder, operation: F) -> ProgressStream
    where
        F: FnOnce(Box<dyn ProgressSink>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Option<ExternalId>, DomainError>> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Result<v1::ProvisionProgress, tonic::Status>>(16);

        tokio::spawn(async move {
            let sink: Box<dyn ProgressSink> = Box::new(StreamSink { sender: tx.clone() });

            let terminal = match operation(sink).await {
                Ok(Some(id)) => v1::ProvisionProgress {
                    event: Some(v1::provision_progress::Event::Success(
                        v1::provision_progress::Success {
                            provider_id: id.as_str().to_owned(),
                        },
                    )),
                },
                Ok(None) => v1::ProvisionProgress {
                    event: Some(v1::provision_progress::Event::Success(
                        v1::provision_progress::Success {
                            provider_id: String::new(),
                        },
                    )),
                },
                Err(error) => v1::ProvisionProgress {
                    event: Some(v1::provision_progress::Event::Failure(
                        v1::provision_progress::Failure {
                            error: failure_message(&error),
                        },
                    )),
                },
            };
            recorder.succeed(&terminal);
            let _ = tx.send(Ok(terminal)).await;
        });

        Box::pin(ReceiverStream::new(rx))
    }

    /// Run a transfer-reporting operation in the background and stream it.
    pub(crate) fn spawn_transfer<F, Fut>(recorder: MutationRecorder, operation: F) -> TransferStream
    where
        F: FnOnce(Box<dyn ProgressSink>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<u8>, DomainError>> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<Result<v1::TransferProgress, tonic::Status>>(16);

        tokio::spawn(async move {
            let sink: Box<dyn ProgressSink> = Box::new(TransferSink { sender: tx.clone() });

            let terminal = match operation(sink).await {
                Ok(archive) => v1::TransferProgress {
                    event: Some(v1::transfer_progress::Event::Completed(
                        v1::transfer_progress::Completed { archive },
                    )),
                },
                Err(error) => v1::TransferProgress {
                    event: Some(v1::transfer_progress::Event::Failed(
                        v1::transfer_progress::Failed {
                            error: failure_message(&error),
                        },
                    )),
                },
            };
            recorder.succeed(&terminal);
            let _ = tx.send(Ok(terminal)).await;
        });

        Box::pin(ReceiverStream::new(rx))
    }

    fn media_kind(kind: i32) -> Result<MediaKind, tonic::Status> {
        match v1::MediaKind::try_from(kind) {
            Ok(v1::MediaKind::Template) => Ok(MediaKind::Template),
            Ok(v1::MediaKind::Iso) => Ok(MediaKind::Iso),
            _ => Err(tonic::Status::invalid_argument(
                "media kind must be template or iso",
            )),
        }
    }

    // --- Media --------------------------------------------------------------

    /// List templates or ISOs across the providers that serve media.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_media(
        &self,
        request: v1::ListMediaRequest,
    ) -> Result<tonic::Response<v1::ListMediaResponse>, tonic::Status> {
        let kind = Self::media_kind(request.kind)?;
        let entries = self
            .runtime()
            .resources()
            .list_media(kind)
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|entry| v1::MediaEntry {
                id: entry.id.as_str().to_owned(),
                name: entry.name,
                kind: kind_to_proto(entry.kind) as i32,
                available: entry.available,
                size_bytes: entry.size_bytes,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListMediaResponse { entries }))
    }

    /// List the curated OS images the node's media providers publish.
    ///
    /// # Errors
    ///
    /// Returns `UNIMPLEMENTED` when no provider serves OS images, or the
    /// provider's failure mapped to a gRPC status.
    pub async fn parity_list_os_images(
        &self,
        _request: v1::ListOsImagesRequest,
    ) -> Result<tonic::Response<v1::ListOsImagesResponse>, tonic::Status> {
        let images = self
            .runtime()
            .resources()
            .list_os_images()
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|image| v1::OsImage {
                alias: image.alias,
                distribution: image.distribution,
                release: image.release,
                variant: image.variant,
                architecture: image.architecture,
                vm: image.vm,
                container: image.container,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListOsImagesResponse { images }))
    }

    /// Download a template or ISO, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) fn parity_download_media(
        &self,
        request: v1::DownloadMediaRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let kind = Self::media_kind(request.kind)?;
        let download = MediaDownload {
            kind,
            id: ExternalId::new(request.id),
            name: request.name,
            source: request.source,
            source_kind: request.source_kind,
            instance_kind: optional_kind_from_proto(request.instance_kind),
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .download_media(download, progress)
                .await
                .map(Some)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Delete a template or ISO.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_delete_media(
        &self,
        request: v1::DeleteMediaRequest,
    ) -> Result<tonic::Response<v1::DeleteMediaResponse>, tonic::Status> {
        let kind = Self::media_kind(request.kind)?;
        self.runtime()
            .resources()
            .delete_media(kind, &ExternalId::new(request.id))
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DeleteMediaResponse {}))
    }

    /// Capture an instance's disks as a template, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_create_template(
        &self,
        request: v1::CreateTemplateRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Media,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let name = request.name;
        let description = request.description;
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .create_template(reference, &name, &description, progress)
                .await
                .map(Some)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Attach an ISO to a CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_attach_iso(
        &self,
        request: v1::AttachIsoRequest,
    ) -> Result<tonic::Response<v1::AttachIsoResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Media,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .attach_iso(
                reference,
                &ExternalId::new(request.iso_id),
                &request.slot,
                request.boot,
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::AttachIsoResponse {}))
    }

    /// Detach the ISO from a CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_detach_iso(
        &self,
        request: v1::DetachIsoRequest,
    ) -> Result<tonic::Response<v1::DetachIsoResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Media,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .detach_iso(reference, &request.slot)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DetachIsoResponse {}))
    }

    // --- Storage ------------------------------------------------------------

    /// List storage pools across the providers that serve storage.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_pools(
        &self,
    ) -> Result<tonic::Response<v1::ListPoolsResponse>, tonic::Status> {
        let pools = self
            .runtime()
            .resources()
            .list_pools()
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|pool| v1::PoolInfo {
                name: pool.name,
                kind: pool.kind,
                total_bytes: pool.total_bytes,
                used_bytes: pool.used_bytes,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListPoolsResponse { pools }))
    }

    /// Create a volume in a pool.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_create_volume(
        &self,
        request: v1::CreateVolumeRequest,
    ) -> Result<tonic::Response<v1::VolumeResponse>, tonic::Status> {
        let volume = self
            .runtime()
            .resources()
            .create_volume(&request.pool, &request.name, request.size_gb)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::VolumeResponse {
            volume: Some(volume_to_proto(volume)),
        }))
    }

    /// Delete a volume from a pool.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_delete_volume(
        &self,
        request: v1::DeleteVolumeRequest,
    ) -> Result<tonic::Response<v1::DeleteVolumeResponse>, tonic::Status> {
        self.runtime()
            .resources()
            .delete_volume(&request.pool, &request.name)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DeleteVolumeResponse {}))
    }

    /// Resize a volume.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_resize_volume(
        &self,
        request: v1::ResizeVolumeRequest,
    ) -> Result<tonic::Response<v1::VolumeResponse>, tonic::Status> {
        let volume = self
            .runtime()
            .resources()
            .resize_volume(&request.pool, &request.name, request.size_gb)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::VolumeResponse {
            volume: Some(volume_to_proto(volume)),
        }))
    }

    /// Grow an instance's disk.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_resize_disk(
        &self,
        request: v1::ResizeDiskRequest,
    ) -> Result<tonic::Response<v1::ResizeDiskResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Storage,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let result = self
            .runtime()
            .resources()
            .resize_disk(
                reference,
                &request.disk,
                request.size_gb,
                request.resize_filesystem,
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ResizeDiskResponse {
            volume_size_gb: result.volume_size_gb,
            filesystem_error: result.filesystem_error.unwrap_or_default(),
        }))
    }

    /// List orphaned disks.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_orphaned_disks(
        &self,
    ) -> Result<tonic::Response<v1::ListOrphanedDisksResponse>, tonic::Status> {
        let disks = self
            .runtime()
            .resources()
            .list_orphaned_disks()
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|disk| v1::OrphanedDiskInfo {
                id: disk.id.as_str().to_owned(),
                pool: disk.pool,
                size_gb: disk.size_gb,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListOrphanedDisksResponse {
            disks,
        }))
    }

    /// Remove an orphaned disk.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_remove_orphaned_disk(
        &self,
        request: v1::RemoveOrphanedDiskRequest,
    ) -> Result<tonic::Response<v1::RemoveOrphanedDiskResponse>, tonic::Status> {
        self.runtime()
            .resources()
            .remove_orphaned_disk(&ExternalId::new(request.id))
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::RemoveOrphanedDiskResponse {}))
    }

    /// List SMART health across the storage providers.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_smart(
        &self,
    ) -> Result<tonic::Response<v1::ListSmartResponse>, tonic::Status> {
        let disks = self
            .runtime()
            .resources()
            .list_smart()
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|disk| v1::SmartDiskInfo {
                device: disk.device,
                health: disk.health,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListSmartResponse { disks }))
    }

    /// List RAID arrays across the storage providers.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_raid(
        &self,
    ) -> Result<tonic::Response<v1::ListRaidResponse>, tonic::Status> {
        let arrays = self
            .runtime()
            .resources()
            .list_raid()
            .await
            .map_err(|error| status_from_error(&error))?
            .into_iter()
            .map(|array| v1::RaidArrayInfo {
                device: array.device,
                state: array.state,
            })
            .collect();
        Ok(tonic::Response::new(v1::ListRaidResponse { arrays }))
    }

    // --- Lifecycle ----------------------------------------------------------

    /// Rebuild an instance from a template, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_rebuild(
        &self,
        request: v1::RebuildRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let rebuild = RebuildRequest {
            template: request.template,
            root_password: request.root_password,
            hostname: if request.hostname.is_empty() {
                None
            } else {
                Some(request.hostname)
            },
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .rebuild(reference, rebuild, progress)
                .await
                .map(|()| None)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Clone an instance, streaming progress and the new provider id.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_clone(
        &self,
        request: v1::CloneRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let clone = CloneRequest {
            name: request.name,
            snapshot: request.snapshot,
            include_disks: request.include_disks,
            target_node: if request.target_node.is_empty() {
                None
            } else {
                Some(request.target_node)
            },
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .clone(reference, clone, progress)
                .await
                .map(Some)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Enable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_rescue(
        &self,
        request: v1::RescueRequest,
    ) -> Result<tonic::Response<v1::RescueResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .rescue(reference, &request.password)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::RescueResponse {}))
    }

    /// Disable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_disable_rescue(
        &self,
        request: v1::DisableRescueRequest,
    ) -> Result<tonic::Response<v1::DisableRescueResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .disable_rescue(reference)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DisableRescueResponse {}))
    }

    /// Resize an instance, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_resize(
        &self,
        request: v1::ResizeRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let resize = ResizeRequest {
            cores: request.cores,
            memory_mb: request.memory_mb,
            disk_gb: request.disk_gb,
            live: request.live,
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .resize(reference, resize, progress)
                .await
                .map(|()| None)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Migrate an instance, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_migrate(
        &self,
        request: v1::MigrateRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let migrate = MigrateRequest {
            target_node: request.target_node,
            live: request.live,
            disk_only: request.disk_only,
            pool: if request.pool.is_empty() {
                None
            } else {
                Some(request.pool)
            },
            format: if request.format.is_empty() {
                None
            } else {
                Some(request.format)
            },
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .migrate(reference, migrate, progress)
                .await
                .map(|()| None)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Move an instance's disk to another pool.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_migrate_disk(
        &self,
        request: v1::MigrateDiskRequest,
    ) -> Result<tonic::Response<v1::MigrateDiskResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .migrate_disk(
                reference,
                MigrateDiskRequest {
                    from_pool: request.from_pool,
                    to_pool: request.to_pool,
                    format: if request.format.is_empty() {
                        None
                    } else {
                        Some(request.format)
                    },
                },
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::MigrateDiskResponse {}))
    }

    /// Cancel an in-progress transfer and discard staged data.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_cancel_transfer(
        &self,
        request: v1::CancelTransferRequest,
    ) -> Result<tonic::Response<v1::CancelTransferResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .cancel_transfer(reference)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::CancelTransferResponse {}))
    }

    /// Export an instance for transfer, streaming progress and the archive.
    ///
    /// # Errors
    ///
    /// Returns the credential refusal or the provider's failure mapped to a
    /// gRPC status.
    pub(crate) async fn parity_export_instance(
        &self,
        request: v1::ExportInstanceRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<TransferStream>, tonic::Status> {
        let provider_id = request.instance.as_ref().map_or_else(
            || request.provider_id.clone(),
            |instance| instance.provider_id.clone(),
        );
        let reference = self
            .typed_instance(
                CapabilityOperation::Transfers,
                request.instance.as_ref(),
                &provider_id,
            )
            .await?;
        let instance = GrantInstance::new(reference.kind().as_str(), reference.id().as_str())
            .map_err(DomainError::from)
            .map_err(|error| status_from_error(&error))?;
        self.grant_authority()?
            .authorize_transfer_action(
                &request.credential,
                agent_core::TRANSFER_EXPORT_ACTION,
                &instance,
                self.now(),
            )
            .map_err(|_| transfer_refused())?;
        let export = ExportRequest {
            target_node: request.target_node,
            allocations: request.allocations,
        };
        let runtime = self.runtime().clone();
        let stream = Self::spawn_transfer(recorder, move |progress| async move {
            runtime
                .transfers()
                .export(reference, export, progress)
                .await
        });
        Ok(tonic::Response::new(stream))
    }

    /// Import an exported instance on the receiving node, streaming progress.
    ///
    /// # Errors
    ///
    /// Returns the grant refusal or the provider's failure mapped to a gRPC
    /// status.
    pub(crate) async fn parity_import_instance(
        &self,
        request: v1::ImportInstanceRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<TransferStream>, tonic::Status> {
        let provider_id = request.instance.as_ref().map_or_else(
            || request.provider_id.clone(),
            |instance| instance.provider_id.clone(),
        );
        let authority = self.grant_authority()?;
        let instance = if request.instance.is_some() {
            let reference = self
                .typed_instance(
                    CapabilityOperation::Transfers,
                    request.instance.as_ref(),
                    &provider_id,
                )
                .await?;
            GrantInstance::new(reference.kind().as_str(), reference.id().as_str())
                .map_err(DomainError::from)
                .map_err(|error| status_from_error(&error))?
        } else {
            // The instance does not exist on this node yet, so the grant's
            // instance binding names the kind; the provider id must match.
            let claims = authority
                .claims_of(&request.credential)
                .map_err(|_| transfer_refused())?;
            let bound = claims.instance().ok_or_else(transfer_refused)?;
            if bound.id() != provider_id {
                return Err(transfer_refused());
            }
            bound.clone()
        };
        authority
            .authorize_transfer_action(
                &request.credential,
                agent_core::TRANSFER_IMPORT_ACTION,
                &instance,
                self.now(),
            )
            .map_err(|_| transfer_refused())?;
        let import = ImportRequest {
            source_node: request.source_node,
            target_node: request.target_node,
            allocations: request.allocations,
        };
        let archive = request.archive;
        let runtime = self.runtime().clone();
        if request.instance.is_some() {
            let reference = self
                .typed_instance(
                    CapabilityOperation::Transfers,
                    request.instance.as_ref(),
                    &provider_id,
                )
                .await?;
            let stream = Self::spawn_transfer(recorder, move |progress| async move {
                runtime
                    .transfers()
                    .import(reference, import, &archive, progress)
                    .await
                    .map(|()| Vec::new())
            });
            return Ok(tonic::Response::new(stream));
        }
        let id = ExternalId::new(provider_id);
        let provider = self
            .registry_ref()
            .transfer_for_import(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let stream = Self::spawn_transfer(recorder, move |progress| async move {
            provider
                .import_instance(&id, import, &archive, progress)
                .await
                .map(|()| Vec::new())
        });
        Ok(tonic::Response::new(stream))
    }

    /// Replace an instance's full configuration; applying the same
    /// configuration twice leaves the instance unchanged.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_update_instance_config(
        &self,
        request: v1::UpdateInstanceConfigRequest,
    ) -> Result<tonic::Response<v1::UpdateInstanceConfigResponse>, tonic::Status> {
        let config = instance_configuration_from_proto(&request)
            .map_err(|error| status_from_error(&error))?;
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .update_config(reference, config)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::UpdateInstanceConfigResponse {}))
    }

    /// Run an instance's install script, streaming progress and the outcome.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub(crate) async fn parity_run_install_script(
        &self,
        request: v1::RunInstallScriptRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<ProgressStream>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let runtime = self.runtime().clone();
        let stream = Self::spawn_progress(recorder, move |progress| async move {
            runtime
                .resources()
                .run_install_script(reference, progress)
                .await
                .map(|()| None)
        });
        Ok(tonic::Response::new(stream))
    }

    /// Push a suspension state change to an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_set_instance_suspended(
        &self,
        request: v1::SetInstanceSuspendedRequest,
    ) -> Result<tonic::Response<v1::SetInstanceSuspendedResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .set_suspended(reference, request.suspended)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::SetInstanceSuspendedResponse {}))
    }

    /// Read the latest install output for an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_get_install_logs(
        &self,
        request: v1::GetInstallLogsRequest,
    ) -> Result<tonic::Response<v1::GetInstallLogsResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let logs = self
            .runtime()
            .resources()
            .install_logs(reference)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::GetInstallLogsResponse { logs }))
    }

    /// Change the guest hostname.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_set_hostname(
        &self,
        request: v1::SetHostnameRequest,
    ) -> Result<tonic::Response<v1::SetHostnameResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .set_hostname(reference, &request.hostname)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::SetHostnameResponse {}))
    }

    /// Change the root password.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_set_root_password(
        &self,
        request: v1::SetRootPasswordRequest,
    ) -> Result<tonic::Response<v1::SetRootPasswordResponse>, tonic::Status> {
        let reference = self
            .typed_instance(
                CapabilityOperation::Lifecycle,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        self.runtime()
            .resources()
            .set_root_password(reference, &request.password)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::SetRootPasswordResponse {}))
    }

    /// Restore an instance from a backup archive.
    ///
    /// A request naming a backup store restores through the backup provider;
    /// a request naming only an archive keeps the node-local lifecycle path.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_restore_backup(
        &self,
        request: v1::RestoreBackupRequest,
    ) -> Result<tonic::Response<v1::RestoreBackupResponse>, tonic::Status> {
        if !request.url.trim().is_empty() {
            if request.store.is_some()
                || !request.archive.trim().is_empty()
                || !request.backup_id.trim().is_empty()
            {
                return Err(tonic::Status::invalid_argument(
                    "a restore names one source",
                ));
            }
            let id = self
                .owned_instance(
                    CapabilityOperation::Backups,
                    request.instance.as_ref(),
                    &request.provider_id,
                )
                .await?;
            let provider = self
                .registry_ref()
                .backups_for_instance(&id)
                .await
                .map_err(|error| status_from_error(&error))?;
            provider
                .restore_backup_from_url(&id, &request.url, request.truncate)
                .await
                .map_err(|error| status_from_error(&error))?;
        } else if let Some(store) = request.store.as_ref() {
            let store =
                backup_store_from_proto(store).map_err(|error| status_from_error(&error))?;
            store
                .require_location()
                .map_err(|error| status_from_error(&error))?;
            let id = self
                .owned_instance(
                    CapabilityOperation::Backups,
                    request.instance.as_ref(),
                    &request.provider_id,
                )
                .await?;
            let provider = self
                .registry_ref()
                .backups_for_instance(&id)
                .await
                .map_err(|error| status_from_error(&error))?;
            provider
                .restore_backup(
                    &id,
                    CoreRestoreBackupRequest {
                        backup_id: request.backup_id,
                        store,
                        truncate: request.truncate,
                    },
                )
                .await
                .map_err(|error| status_from_error(&error))?;
        } else {
            if request.archive.trim().is_empty() {
                return Err(tonic::Status::invalid_argument(
                    "a restore needs an archive, a backup store, or a URL",
                ));
            }
            let reference = self
                .typed_instance(
                    CapabilityOperation::Lifecycle,
                    request.instance.as_ref(),
                    &request.provider_id,
                )
                .await?;
            self.runtime()
                .resources()
                .restore_backup(reference, &request.archive)
                .await
                .map_err(|error| status_from_error(&error))?;
        }
        Ok(tonic::Response::new(v1::RestoreBackupResponse {}))
    }

    // --- Network ------------------------------------------------------------

    /// Apply firewall rules to an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_apply_firewall(
        &self,
        request: v1::ApplyFirewallRequest,
    ) -> Result<tonic::Response<v1::ApplyFirewallResponse>, tonic::Status> {
        let provider_id = request.instance.as_ref().map_or_else(
            || request.provider_id.clone(),
            |instance| instance.provider_id.clone(),
        );
        if provider_id.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("provider_id is required"));
        }
        self.verify_instance_if_typed(request.instance.as_ref())
            .await?;
        let kind = match request.instance.as_ref() {
            Some(instance) => instance_ref_from_proto(instance)
                .map_err(|error| status_from_error(&error))?
                .kind(),
            None => kind_from_proto(request.kind).map_err(|error| status_from_error(&error))?,
        };
        let public_ip = parse_public_ip(&request.public_ip)?;
        let public_ipv6 = parse_public_ipv6(&request.public_ipv6)?;
        let public_ipv6_prefix = parse_public_ipv6_prefix(&request.public_ipv6_prefix)?;
        let target = InstanceFirewallTarget {
            provider_id: provider_id.clone(),
            kind,
            public_ip,
            public_ipv6,
            public_ipv6_prefix,
        };
        let rules = firewall_rules_from_proto(request.rules);
        match self.runtime().firewall().apply(&target, &rules).await {
            Ok(()) => return Ok(tonic::Response::new(v1::ApplyFirewallResponse {})),
            Err(DomainError::Unsupported(_)) => {}
            Err(error) => return Err(status_from_error(&error)),
        }
        let id = self
            .owned_instance(
                CapabilityOperation::Network,
                request.instance.as_ref(),
                &provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .network_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .apply_firewall(&id, &rules)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ApplyFirewallResponse {}))
    }

    /// Remove firewall rules from an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_remove_firewall(
        &self,
        request: v1::RemoveFirewallRequest,
    ) -> Result<tonic::Response<v1::RemoveFirewallResponse>, tonic::Status> {
        self.verify_instance_if_typed(request.instance.as_ref())
            .await?;
        match self.runtime().firewall().bypass(&request.provider_id).await {
            Ok(()) | Err(DomainError::NotFound { .. }) => {
                return Ok(tonic::Response::new(v1::RemoveFirewallResponse {}));
            }
            Err(DomainError::Unsupported(_)) => {}
            Err(error) => return Err(status_from_error(&error)),
        }
        let id = self
            .owned_instance(
                CapabilityOperation::Network,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .network_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .remove_firewall(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::RemoveFirewallResponse {}))
    }

    /// Read one instance's firewall state.
    ///
    /// # Errors
    ///
    /// Returns `UNIMPLEMENTED` when the agent has no node firewall, or the
    /// firewall's failure mapped to a gRPC status.
    pub async fn parity_get_instance_firewall(
        &self,
        request: v1::GetInstanceFirewallRequest,
    ) -> Result<tonic::Response<v1::InstanceFirewallState>, tonic::Status> {
        self.verify_instance_if_typed(request.instance.as_ref())
            .await?;
        let state = self
            .runtime()
            .firewall()
            .state(&request.provider_id)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(instance_firewall_to_proto(&state)))
    }

    /// Add or replace a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns `UNIMPLEMENTED` without a node firewall, or the firewall's
    /// failure mapped to a gRPC status.
    pub async fn parity_add_dynamic_mapping(
        &self,
        request: v1::AddDynamicMappingRequest,
    ) -> Result<tonic::Response<v1::AddDynamicMappingResponse>, tonic::Status> {
        self.verify_instance_if_typed(request.instance.as_ref())
            .await?;
        let public_port = port_from_u32(request.public_port)?;
        let private_port = port_from_u32(request.private_port)?;
        let mapping = self
            .runtime()
            .firewall()
            .add_dynamic_mapping(
                &request.provider_id,
                &DynamicMappingRequest {
                    protocol: request.protocol,
                    public_port,
                    private_port,
                    ttl_seconds: request.ttl_seconds,
                    description: request.description,
                },
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::AddDynamicMappingResponse {
            mapping: Some(dynamic_mapping_to_proto(&mapping)),
        }))
    }

    /// Remove a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns `UNIMPLEMENTED` without a node firewall, or the firewall's
    /// failure mapped to a gRPC status.
    pub async fn parity_remove_dynamic_mapping(
        &self,
        request: v1::RemoveDynamicMappingRequest,
    ) -> Result<tonic::Response<v1::RemoveDynamicMappingResponse>, tonic::Status> {
        self.verify_instance_if_typed(request.instance.as_ref())
            .await?;
        let public_port = port_from_u32(request.public_port)?;
        self.runtime()
            .firewall()
            .remove_dynamic_mapping(&request.provider_id, &request.protocol, public_port)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::RemoveDynamicMappingResponse {}))
    }

    /// Configure a VPC subnet.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_configure_vpc_subnet(
        &self,
        request: v1::ConfigureVpcSubnetRequest,
    ) -> Result<tonic::Response<v1::ConfigureVpcSubnetResponse>, tonic::Status> {
        let providers = self.registry_ref().network_providers();
        let provider = providers
            .into_iter()
            .next()
            .ok_or_else(|| status_from_error(&DomainError::unsupported("network")))?;
        provider
            .configure_vpc_subnet(&VpcSubnetConfig {
                subnet_id: request.subnet_id,
                cidr: request.cidr,
                gateway: request.gateway,
                dhcp: request.dhcp,
            })
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ConfigureVpcSubnetResponse {}))
    }

    /// Configure a VPC tunnel.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_configure_vpc_tunnel(
        &self,
        request: v1::ConfigureVpcTunnelRequest,
    ) -> Result<tonic::Response<v1::ConfigureVpcTunnelResponse>, tonic::Status> {
        let providers = self.registry_ref().network_providers();
        let provider = providers
            .into_iter()
            .next()
            .ok_or_else(|| status_from_error(&DomainError::unsupported("network")))?;
        provider
            .configure_vpc_tunnel(&VpcTunnelConfig {
                peering_id: request.peering_id,
                local_vpc: request.local_vpc,
                remote_vpc: request.remote_vpc,
                endpoint: request.endpoint,
            })
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ConfigureVpcTunnelResponse {}))
    }

    /// Rebuild DHCP on a network.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_rebuild_dhcp(
        &self,
        request: v1::RebuildDhcpRequest,
    ) -> Result<tonic::Response<v1::RebuildDhcpResponse>, tonic::Status> {
        let providers = self.registry_ref().network_providers();
        let provider = providers
            .into_iter()
            .next()
            .ok_or_else(|| status_from_error(&DomainError::unsupported("network")))?;
        provider
            .rebuild_dhcp(&request.network)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::RebuildDhcpResponse {}))
    }

    /// Read one instance's bandwidth counters.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_get_bandwidth_usage(
        &self,
        request: v1::GetBandwidthUsageRequest,
    ) -> Result<tonic::Response<v1::GetBandwidthUsageResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Network,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .network_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let usage = provider
            .bandwidth_usage(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::GetBandwidthUsageResponse {
            rx_bytes: usage.rx_bytes,
            tx_bytes: usage.tx_bytes,
        }))
    }

    /// Apply speed caps to an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_apply_speed_caps(
        &self,
        request: v1::ApplySpeedCapsRequest,
    ) -> Result<tonic::Response<v1::ApplySpeedCapsResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Network,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .network_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .apply_speed_caps(&id, request.upload_kbps, request.download_kbps)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ApplySpeedCapsResponse {}))
    }

    // --- Console (VNC) ------------------------------------------------------

    /// Open a VNC session for an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_open_vnc(
        &self,
        request: v1::OpenVncRequest,
    ) -> Result<tonic::Response<v1::VncSessionResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Vnc,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .console_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let session = provider
            .open_vnc(&id, &request.keymap)
            .await
            .map_err(|error| status_from_error(&error))?;
        let (host, port, websocket_path) = match self.vnc_endpoint() {
            Some((host, port)) => (host.clone(), *port, "/vnc".to_owned()),
            None => (
                session.host,
                session.port,
                session.websocket_path.unwrap_or_default(),
            ),
        };
        Ok(tonic::Response::new(v1::VncSessionResponse {
            provider_id: session.provider_id.as_str().to_owned(),
            host,
            port: u32::from(port),
            password: session.password,
            keymap: session.keymap,
            websocket_path,
        }))
    }

    /// Set the instance's VNC password.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_set_vnc_password(
        &self,
        request: v1::SetVncPasswordRequest,
    ) -> Result<tonic::Response<v1::SetVncPasswordResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Vnc,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .console_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .set_vnc_password(&id, &request.password)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::SetVncPasswordResponse {}))
    }

    /// List the VNC keymaps the node's console providers support.
    ///
    /// # Errors
    ///
    /// Returns the provider failure mapped to a gRPC status.
    pub fn parity_list_vnc_keymaps(
        &self,
    ) -> Result<tonic::Response<v1::ListVncKeymapsResponse>, tonic::Status> {
        Ok(tonic::Response::new(v1::ListVncKeymapsResponse {
            keymaps: self.registry_ref().vnc_keymaps(),
        }))
    }

    // --- Passthrough --------------------------------------------------------

    /// List passthrough devices across the providers that serve them.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_passthrough_devices(
        &self,
    ) -> Result<tonic::Response<v1::ListPassthroughDevicesResponse>, tonic::Status> {
        let mut devices = Vec::new();
        for provider in self.registry_ref().passthrough_providers() {
            let listed = provider
                .list_passthrough_devices()
                .await
                .map_err(|error| status_from_error(&error))?;
            devices.extend(listed.into_iter().map(|device| {
                v1::PassthroughDeviceInfo {
                    id: device.id.as_str().to_owned(),
                    name: device.name,
                    kind: device.kind.as_str().to_owned(),
                    vendor: device.vendor,
                    product: device.product,
                    assigned_to: device
                        .assigned_to
                        .map_or_else(String::new, |id| id.as_str().to_owned()),
                }
            }));
        }
        Ok(tonic::Response::new(v1::ListPassthroughDevicesResponse {
            devices,
        }))
    }

    /// Attach a passthrough device to an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_attach_passthrough_device(
        &self,
        request: v1::AttachPassthroughDeviceRequest,
    ) -> Result<tonic::Response<v1::AttachPassthroughDeviceResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Passthrough,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .passthrough_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let kind = passthrough_kind(&request.kind)?;
        provider
            .attach_passthrough_device(&id, &ExternalId::new(request.device_id), kind)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::AttachPassthroughDeviceResponse {}))
    }

    /// Detach a passthrough device from an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_detach_passthrough_device(
        &self,
        request: v1::DetachPassthroughDeviceRequest,
    ) -> Result<tonic::Response<v1::DetachPassthroughDeviceResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Passthrough,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .passthrough_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .detach_passthrough_device(&id, &ExternalId::new(request.device_id))
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DetachPassthroughDeviceResponse {}))
    }

    /// Run one non-interactive command inside an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_exec_instance(
        &self,
        request: v1::ExecInstanceRequest,
    ) -> Result<tonic::Response<v1::ExecInstanceResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Exec,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .exec_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let output = provider
            .exec(&id, &request.command)
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::ExecInstanceResponse {
            exit_code: output.exit_code,
            stdout: output.stdout,
            stderr: output.stderr,
        }))
    }
    // --- Files --------------------------------------------------------------

    /// List one directory of an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_list_files(
        &self,
        request: v1::ListFilesRequest,
    ) -> Result<tonic::Response<v1::ListFilesResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entries = provider
            .list_files(&id, &path)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::ListFilesResponse {
            entries: entries.into_iter().map(file_entry_to_proto).collect(),
        }))
    }

    /// Search recursively under a root for entries matching a pattern.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_search_files(
        &self,
        request: v1::SearchFilesRequest,
    ) -> Result<tonic::Response<v1::SearchFilesResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entries = provider
            .search_files(&id, &path, &request.pattern)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::SearchFilesResponse {
            entries: entries.into_iter().map(file_entry_to_proto).collect(),
        }))
    }

    /// Read a file's bytes.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_read_file(
        &self,
        request: v1::ReadFileRequest,
    ) -> Result<tonic::Response<v1::ReadFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let file = provider
            .read_file(&id, &path, request.max_bytes)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::ReadFileResponse {
            content: file.content,
            entry: Some(file_entry_to_proto(file.entry)),
        }))
    }

    /// Write a file's bytes.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_write_file(
        &self,
        request: v1::WriteFileRequest,
    ) -> Result<tonic::Response<v1::WriteFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let size = u64::try_from(request.content.len()).unwrap_or(u64::MAX);
        agent_core::check_upload_size(self.upload_limit_bytes(), 0, size)
            .map_err(|error| status_from_file_error(&error))?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .write_file(&id, &path, &request.content)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::WriteFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Create a directory inside an instance.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_create_directory(
        &self,
        request: v1::CreateDirectoryRequest,
    ) -> Result<tonic::Response<v1::CreateDirectoryResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .create_directory(&id, &path)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::CreateDirectoryResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Rename or move an entry.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_rename_file(
        &self,
        request: v1::RenameFileRequest,
    ) -> Result<tonic::Response<v1::RenameFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .rename_file(&id, &source, &destination)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::RenameFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Copy an entry.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_copy_file(
        &self,
        request: v1::CopyFileRequest,
    ) -> Result<tonic::Response<v1::CopyFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .copy_file(&id, &source, &destination)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::CopyFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Delete exact paths or wildcard patterns.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_delete_files(
        &self,
        request: v1::DeleteFilesRequest,
    ) -> Result<tonic::Response<v1::DeleteFilesResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let paths = request
            .paths
            .iter()
            .map(|path| root_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let deleted = provider
            .delete_files(&id, &paths)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::DeleteFilesResponse { deleted }))
    }

    /// Change an entry's permission bits.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_chmod_file(
        &self,
        request: v1::ChmodFileRequest,
    ) -> Result<tonic::Response<v1::ChmodFileResponse>, tonic::Status> {
        validate_permissions(&request.permissions)
            .map_err(|error| status_from_file_error(&error))?;
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .chmod_file(&id, &path, &request.permissions)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::ChmodFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Compress entries into an archive.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_compress_files(
        &self,
        request: v1::CompressFilesRequest,
    ) -> Result<tonic::Response<v1::CompressFilesResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let destination = root_path(&request.destination)?;
        let sources = request
            .sources
            .iter()
            .map(|path| root_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .compress_files(&id, &destination, &sources, &request.format)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::CompressFilesResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Decompress an archive into a directory.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_decompress_file(
        &self,
        request: v1::DecompressFileRequest,
    ) -> Result<tonic::Response<v1::DecompressFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let source = root_path(&request.source)?;
        let destination = root_path(&request.destination)?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entries = provider
            .decompress_file(&id, &source, &destination)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::DecompressFileResponse {
            entries: entries.into_iter().map(file_entry_to_proto).collect(),
        }))
    }

    /// Download a URL into an instance directory.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_pull_file(
        &self,
        request: v1::PullFileRequest,
    ) -> Result<tonic::Response<v1::PullFileResponse>, tonic::Status> {
        let id = self
            .owned_instance(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let directory = root_path(&request.directory)?;
        directory
            .join(&request.filename)
            .map_err(|error| status_from_file_error(&error))?;
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .pull_file(
                &id,
                &request.url,
                &directory,
                &request.filename,
                &request.header,
            )
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::PullFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    /// Download a file through a panel-signed asymmetric file grant.
    ///
    /// The node verifies the grant with public material only; file bytes for
    /// the file manager and signed URLs travel through the file tunnel instead.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_download_file(
        &self,
        request: v1::DownloadFileRequest,
    ) -> Result<tonic::Response<v1::DownloadFileResponse>, tonic::Status> {
        let reference = self
            .owned_reference(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let instance = GrantInstance::new(reference.kind().as_str(), reference.id().as_str())
            .map_err(|error| status_from_error(&DomainError::from(error)))?;
        self.grant_authority()?
            .authorize_operation(
                &request.token,
                FILE_DOWNLOAD_ACTION,
                Some(instance),
                Some(path.as_str()),
                None,
                self.now(),
            )
            .map_err(|error| status_from_error(&error))?;
        let id = reference.into_id();
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let content = provider
            .download_file(&id, &path, &request.token)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::DownloadFileResponse {
            content,
            entry: None,
        }))
    }

    /// Upload a file through a panel-signed asymmetric file grant.
    ///
    /// The node verifies the grant with public material only and enforces its
    /// upload limit.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_upload_file(
        &self,
        request: v1::UploadFileRequest,
    ) -> Result<tonic::Response<v1::UploadFileResponse>, tonic::Status> {
        let reference = self
            .owned_reference(
                CapabilityOperation::Files,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let path = root_path(&request.path)?;
        let size = u64::try_from(request.content.len()).unwrap_or(u64::MAX);
        let instance = GrantInstance::new(reference.kind().as_str(), reference.id().as_str())
            .map_err(|error| status_from_error(&DomainError::from(error)))?;
        self.grant_authority()?
            .authorize_operation(
                &request.token,
                FILE_UPLOAD_ACTION,
                Some(instance),
                Some(path.as_str()),
                Some(size),
                self.now(),
            )
            .map_err(|error| status_from_error(&error))?;
        let limit = check_upload_size(self.upload_limit_bytes(), request.max_bytes, size)
            .map_err(|error| status_from_file_error(&error))?;
        let id = reference.into_id();
        let provider = self
            .registry_ref()
            .files_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let entry = provider
            .upload_file(&id, &path, &request.content, &request.token, limit)
            .await
            .map_err(|error| status_from_file_error(&error))?;
        Ok(tonic::Response::new(v1::UploadFileResponse {
            entry: Some(file_entry_to_proto(entry)),
        }))
    }

    // --- Backups ------------------------------------------------------------

    /// Start a backup and stream its progress.
    ///
    /// # Errors
    ///
    /// Returns a status when the request is invalid or the provider cannot
    /// serve backups.
    pub(crate) async fn parity_create_backup(
        &self,
        request: v1::CreateBackupRequest,
        recorder: MutationRecorder,
    ) -> Result<tonic::Response<BackupStream>, tonic::Status> {
        if request.backup_id.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("a backup needs an id"));
        }
        if request.name.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("a backup needs a name"));
        }
        let store = request
            .store
            .as_ref()
            .ok_or_else(|| tonic::Status::invalid_argument("a backup needs a store"))?;
        let store = backup_store_from_proto(store).map_err(|error| status_from_error(&error))?;

        let id = self
            .owned_instance(
                CapabilityOperation::Backups,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .backups_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let backup_id = request.backup_id.clone();
        let core_request = CreateBackupRequest {
            backup_id: request.backup_id,
            name: request.name,
            ignored_files: request.ignored_files,
            include_configuration: request.include_configuration,
            configuration: request.configuration,
            store,
        };

        let (tx, rx) = mpsc::channel::<Result<v1::BackupProgress, tonic::Status>>(16);
        tokio::spawn(async move {
            let sink: Box<dyn BackupProgressSink> =
                Box::new(BackupStreamSink { sender: tx.clone() });
            let terminal = match provider.create_backup(&id, core_request, sink).await {
                Ok(archive) => v1::BackupProgress {
                    event: Some(v1::backup_progress::Event::Completed(
                        backup_completed_to_proto(archive),
                    )),
                },
                Err(error) => v1::BackupProgress {
                    event: Some(v1::backup_progress::Event::Failed(
                        v1::backup_progress::Failed {
                            backup_id,
                            error: error.to_string(),
                        },
                    )),
                },
            };
            recorder.succeed(&terminal);
            let _ = tx.send(Ok(terminal)).await;
        });

        Ok(tonic::Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    /// Delete a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns the provider's failure mapped to a gRPC status.
    pub async fn parity_delete_backup(
        &self,
        request: v1::DeleteBackupRequest,
    ) -> Result<tonic::Response<v1::DeleteBackupResponse>, tonic::Status> {
        if request.backup_id.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("a backup needs an id"));
        }
        let store = request
            .store
            .as_ref()
            .ok_or_else(|| tonic::Status::invalid_argument("a delete needs a store"))?;
        let store = backup_store_from_proto(store).map_err(|error| status_from_error(&error))?;
        store
            .require_location()
            .map_err(|error| status_from_error(&error))?;

        let id = self
            .owned_instance(
                CapabilityOperation::Backups,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .backups_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        provider
            .delete_backup(
                &id,
                DeleteBackupRequest {
                    backup_id: request.backup_id,
                    store,
                },
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DeleteBackupResponse {}))
    }

    /// Download a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns a status when the request is invalid, the provider does not
    /// serve backups, or the archive cannot be read.
    pub async fn parity_download_backup(
        &self,
        request: v1::DownloadBackupRequest,
    ) -> Result<tonic::Response<v1::DownloadBackupResponse>, tonic::Status> {
        if request.backup_id.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("a backup needs an id"));
        }
        let store = request
            .store
            .as_ref()
            .ok_or_else(|| tonic::Status::invalid_argument("a download needs a store"))?;
        let store = backup_store_from_proto(store).map_err(|error| status_from_error(&error))?;
        store
            .require_location()
            .map_err(|error| status_from_error(&error))?;
        let id = self
            .owned_instance(
                CapabilityOperation::Backups,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider = self
            .registry_ref()
            .backups_for_instance(&id)
            .await
            .map_err(|error| status_from_error(&error))?;
        let content = provider
            .download_backup(
                &id,
                DownloadBackupRequest {
                    backup_id: request.backup_id,
                    store,
                },
            )
            .await
            .map_err(|error| status_from_error(&error))?;
        Ok(tonic::Response::new(v1::DownloadBackupResponse { content }))
    }
}

/// The protocol form of a media kind.
fn kind_to_proto(kind: MediaKind) -> v1::MediaKind {
    match kind {
        MediaKind::Template => v1::MediaKind::Template,
        MediaKind::Iso => v1::MediaKind::Iso,
    }
}

fn volume_to_proto(volume: agent_core::storage::VolumeInfo) -> v1::VolumeInfo {
    v1::VolumeInfo {
        name: volume.name,
        pool: volume.pool,
        size_gb: volume.size_gb,
        attached_to: volume
            .attached_to
            .map_or_else(String::new, |id| id.as_str().to_owned()),
    }
}

fn passthrough_kind(kind: &str) -> Result<agent_core::passthrough::PassthroughKind, tonic::Status> {
    match kind {
        "pci" => Ok(agent_core::passthrough::PassthroughKind::Pci),
        "usb" => Ok(agent_core::passthrough::PassthroughKind::Usb),
        other => Err(tonic::Status::invalid_argument(format!(
            "unsupported passthrough kind `{other}`"
        ))),
    }
}

/// Turns a provider's progress into the protocol's messages.
struct StreamSink {
    sender: mpsc::Sender<Result<v1::ProvisionProgress, tonic::Status>>,
}

impl StreamSink {
    async fn send(&self, event: v1::provision_progress::Event) {
        let _ = self
            .sender
            .send(Ok(v1::ProvisionProgress { event: Some(event) }))
            .await;
    }
}

/// Turns a transfer's progress into the protocol's messages.
struct TransferSink {
    sender: mpsc::Sender<Result<v1::TransferProgress, tonic::Status>>,
}

impl TransferSink {
    async fn send(&self, event: v1::transfer_progress::Event) {
        let _ = self
            .sender
            .send(Ok(v1::TransferProgress { event: Some(event) }))
            .await;
    }
}

#[async_trait::async_trait]
impl ProgressSink for TransferSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.send(v1::transfer_progress::Event::Step(
            v1::transfer_progress::Step {
                message: message.to_owned(),
                percent,
            },
        ))
        .await;
    }

    async fn succeeded(&mut self, _id: &ExternalId) {}

    async fn failed(&mut self, _error: &DomainError) {}
}

#[async_trait::async_trait]
impl ProgressSink for StreamSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.send(v1::provision_progress::Event::Step(
            v1::provision_progress::Step {
                message: message.to_owned(),
                percent,
            },
        ))
        .await;
    }

    async fn succeeded(&mut self, id: &ExternalId) {
        self.send(v1::provision_progress::Event::Success(
            v1::provision_progress::Success {
                provider_id: id.as_str().to_owned(),
            },
        ))
        .await;
    }

    async fn failed(&mut self, error: &DomainError) {
        self.send(v1::provision_progress::Event::Failure(
            v1::provision_progress::Failure {
                error: error.to_string(),
            },
        ))
        .await;
    }
}

/// The progress sink a backup creation streams through.
struct BackupStreamSink {
    sender: mpsc::Sender<Result<v1::BackupProgress, tonic::Status>>,
}

#[async_trait::async_trait]
impl BackupProgressSink for BackupStreamSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        let _ = self
            .sender
            .send(Ok(v1::BackupProgress {
                event: Some(v1::backup_progress::Event::Step(
                    v1::backup_progress::Step {
                        message: message.to_owned(),
                        percent,
                    },
                )),
            }))
            .await;
    }
}

/// Parse a wire path and confine it to the instance root.
fn root_path(path: &str) -> Result<RootPath, tonic::Status> {
    RootPath::parse(path).map_err(|error| status_from_file_error(&error))
}

fn parse_public_ip(text: &str) -> Result<Option<Ipv4Addr>, tonic::Status> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<Ipv4Addr>()
        .map(Some)
        .map_err(|_| tonic::Status::invalid_argument(format!("invalid public_ip `{trimmed}`")))
}

fn parse_public_ipv6(text: &str) -> Result<Option<Ipv6Addr>, tonic::Status> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<Ipv6Addr>()
        .map(Some)
        .map_err(|_| tonic::Status::invalid_argument(format!("invalid public_ipv6 `{trimmed}`")))
}

fn parse_public_ipv6_prefix(text: &str) -> Result<Option<Ipv6Prefix>, tonic::Status> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ipv6Prefix::parse(trimmed).map(Some).map_err(|_| {
        tonic::Status::invalid_argument(format!("invalid public_ipv6_prefix `{trimmed}`"))
    })
}

fn port_from_u32(port: u32) -> Result<u16, tonic::Status> {
    u16::try_from(port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| tonic::Status::invalid_argument("port must be between 1 and 65535"))
}

fn firewall_rules_from_proto(rules: Vec<v1::FirewallRuleSpec>) -> Vec<FirewallRuleSpec> {
    rules
        .into_iter()
        .map(|rule| FirewallRuleSpec {
            action: rule.action,
            protocol: rule.protocol,
            source: rule.source,
            destination: rule.destination,
            ports: rule.ports,
        })
        .collect()
}

fn firewall_rule_to_proto(rule: &FirewallRuleSpec) -> v1::FirewallRuleSpec {
    v1::FirewallRuleSpec {
        action: rule.action.clone(),
        protocol: rule.protocol.clone(),
        source: rule.source.clone(),
        destination: rule.destination.clone(),
        ports: rule.ports.clone(),
    }
}

fn dynamic_mapping_to_proto(mapping: &DynamicMapping) -> v1::DynamicPortMapping {
    v1::DynamicPortMapping {
        protocol: mapping.protocol.clone(),
        public_port: u32::from(mapping.public_port),
        private_port: u32::from(mapping.private_port),
        description: mapping.description.clone(),
        expires_at_unix_ms: i64::try_from(mapping.expires_at_unix_ms).unwrap_or(i64::MAX),
    }
}

fn instance_firewall_to_proto(state: &CoreInstanceFirewallState) -> v1::InstanceFirewallState {
    v1::InstanceFirewallState {
        provider_id: state.provider_id.clone(),
        kind: instance_kind_to_proto(state.kind) as i32,
        public_ip: state
            .public_ip
            .map_or_default(|address| address.to_string()),
        private_cidr: state.network.cidr(),
        private_ip: state.network.address().to_string(),
        enabled: state.enabled,
        rules: state.rules.iter().map(firewall_rule_to_proto).collect(),
        mappings: state
            .mappings
            .iter()
            .map(dynamic_mapping_to_proto)
            .collect(),
        public_ipv6: state
            .public_ipv6
            .map_or_default(|address| address.to_string()),
        public_ipv6_prefix: state
            .public_ipv6_prefix
            .map_or_default(|prefix| prefix.cidr()),
        private_cidr_v6: state.network.v6_cidr(),
        private_ip_v6: state.network.v6_address().to_string(),
    }
}

fn transfer_refused() -> tonic::Status {
    tonic::Status::permission_denied(
        "the transfer grant is invalid, expired, replayed, or scoped elsewhere",
    )
}
