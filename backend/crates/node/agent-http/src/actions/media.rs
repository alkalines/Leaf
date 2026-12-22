//! `media.*` handlers over the provider media port.

use std::sync::Arc;

use agent_api as api;
use agent_core::media::MediaDownload;
use agent_core::provider::ExternalId;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

use super::{ok, parse, respond_empty};
use crate::convert::{kind_from_api, media_kind_from_api, media_kind_to_api};
use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    pub(crate) async fn media_list(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ListMediaRequest = parse(data)?;
        let kind = media_kind_from_api(request.kind);
        let mut entries = Vec::new();
        for provider in self.registry.media_providers() {
            let listed = provider
                .list_media(kind)
                .await
                .map_err(|error| action_error(&error))?;
            entries.extend(listed.into_iter().map(|entry| api::MediaEntry {
                id: entry.id.as_str().to_owned(),
                name: entry.name,
                kind: media_kind_to_api(entry.kind),
                available: entry.available,
                size_bytes: entry.size_bytes,
            }));
        }
        ok(&api::ListMediaResponse { entries })
    }

    pub(crate) async fn media_list_os_images(
        &self,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let mut providers = Vec::new();
        for provider in self.registry.media_providers() {
            if provider.supports_os_images() {
                providers.push(provider);
            }
        }
        if providers.is_empty() {
            return Err(action_error(&DomainError::unsupported("os images")));
        }
        let mut images = Vec::new();
        for provider in providers {
            let listed = provider
                .list_os_images()
                .await
                .map_err(|error| action_error(&error))?;
            images.extend(listed.into_iter().map(|image| api::OsImage {
                alias: image.alias,
                distribution: image.distribution,
                release: image.release,
                variant: image.variant,
                architecture: image.architecture,
                vm: image.vm,
                container: image.container,
            }));
        }
        ok(&json!({ "images": images }))
    }

    pub(crate) fn media_download(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DownloadMediaRequest = parse(data)?;
        let kind = media_kind_from_api(request.kind);
        let provider = self
            .registry
            .media_providers()
            .into_iter()
            .next()
            .ok_or_else(|| action_error(&DomainError::unsupported("media")))?;
        let download = MediaDownload {
            kind,
            id: ExternalId::new(request.id),
            name: request.name,
            source: request.source,
            source_kind: request.source_kind,
            instance_kind: request.instance_kind.map(kind_from_api),
        };
        self.start_operation("media.download", move |sink| async move {
            let id = provider
                .download_media(download, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({ "provider_id": id.as_str() }))
        })
    }

    pub(crate) async fn media_delete(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeleteMediaRequest = parse(data)?;
        let kind = media_kind_from_api(request.kind);
        let provider = self
            .registry
            .media_providers()
            .into_iter()
            .next()
            .ok_or_else(|| action_error(&DomainError::unsupported("media")))?;
        respond_empty(
            provider
                .delete_media(kind, &ExternalId::new(request.id))
                .await,
        )
    }

    pub(crate) async fn media_create_template(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateTemplateRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .media_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        self.start_operation("media.create_template", move |sink| async move {
            let new_id = provider
                .create_template(&id, &request.name, &request.description, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({ "provider_id": new_id.as_str() }))
        })
    }

    pub(crate) async fn media_attach_iso(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::AttachIsoRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .media_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .attach_iso(
                    &id,
                    &ExternalId::new(request.iso_id),
                    &request.slot,
                    request.boot,
                )
                .await,
        )
    }

    pub(crate) async fn media_detach_iso(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::media::DetachIsoRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .media_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.detach_iso(&id, &request.slot).await)
    }
}
