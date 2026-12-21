//! `MediaService`: templates, ISOs, and media groups.
//!
//! Node availability is reported through the node gateway's `list_media`
//! operation. A template or ISO becomes usable on a node only after the node
//! confirms it, which is what [`MediaService::refresh_availability`] records.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_media::{
    Architecture, Iso, IsoId, IsoRepository, MediaGroup, MediaGroupId, MediaGroupRepository,
    MediaSource, MediaStatus, Template, TemplateDownloadMode, TemplateFormat, TemplateId,
    TemplateKind, TemplateRepository,
};
use domain_nodes::NodeGateway;
use domain_nodes::gateway::NodeGatewayParity;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

/// What a caller supplies to register a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTemplate {
    /// The display name.
    pub name: String,
    /// The distribution name.
    pub distribution: String,
    /// The version string.
    pub version: String,
    /// The image variant, empty when the distribution has only one.
    pub variant: String,
    /// The target architecture.
    pub architecture: Architecture,
    /// The image format.
    pub format: TemplateFormat,
    /// The virtualization kind the template serves.
    pub kind: TemplateKind,
    /// Where the image comes from.
    pub source: MediaSource,
    /// How the image is made available to nodes.
    pub download_mode: TemplateDownloadMode,
    /// The optional description.
    pub description: String,
    /// The optional media group.
    pub media_group: Option<MediaGroupId>,
}

/// What a caller supplies to register an ISO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIso {
    /// The display name.
    pub name: String,
    /// Where the image comes from.
    pub source: MediaSource,
    /// The distribution name.
    pub distribution: String,
    /// The target architecture.
    pub architecture: Architecture,
    /// The owner for a personal ISO, or `None` for the library.
    pub owner: Option<UserId>,
    /// The optional media group.
    pub media_group: Option<MediaGroupId>,
}

pub struct MediaService {
    templates: Arc<dyn TemplateRepository>,
    isos: Arc<dyn IsoRepository>,
    groups: Arc<dyn MediaGroupRepository>,
    gateway: Arc<dyn NodeGateway>,
    nodes: Arc<dyn domain_nodes::NodeRepository>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
}

impl MediaService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        templates: Arc<dyn TemplateRepository>,
        isos: Arc<dyn IsoRepository>,
        groups: Arc<dyn MediaGroupRepository>,
        gateway: Arc<dyn NodeGateway>,
        nodes: Arc<dyn domain_nodes::NodeRepository>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
    ) -> Self {
        Self {
            templates,
            isos,
            groups,
            gateway,
            nodes,
            tasks,
        }
    }

    /// Every template, optionally filtered by distribution, architecture, and
    /// node, and narrowed to those visible to `viewer`'s groups.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_templates(
        &self,
        viewer: Option<UserId>,
        distribution: Option<&str>,
        architecture: Option<Architecture>,
        node: Option<NodeId>,
        kind: Option<TemplateKind>,
    ) -> Result<Vec<Template>, DomainError> {
        let mut templates = self.templates.list().await?;
        if let Some(distribution) = distribution {
            templates.retain(|template| template.distribution() == distribution);
        }
        if let Some(architecture) = architecture {
            templates.retain(|template| template.architecture() == architecture);
        }
        if let Some(node) = node {
            templates.retain(|template| template.is_available_on(node));
        }
        if let Some(kind) = kind {
            templates.retain(|template| template.kind() == kind);
        }
        if let Some(viewer) = viewer {
            let groups = self.groups_for(viewer).await?;
            templates.retain(|template| template.visible_to(&groups));
        }
        Ok(templates)
    }

    /// Register a template in `pending`, refusing a duplicate filename.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a template with the name exists
    /// and [`DomainError::Validation`] when a required field is blank.
    pub async fn create_template(&self, new: NewTemplate) -> Result<Template, DomainError> {
        if self.templates.find_by_name(&new.name).await?.is_some() {
            return Err(DomainError::conflict(
                "a template with this filename exists",
            ));
        }
        let mut template = Template::new(
            TemplateId::new(),
            new.name,
            new.distribution,
            new.version,
            new.architecture,
            new.format,
            new.kind,
            new.source,
        )?;
        template.set_description(new.description);
        template.set_media_group(new.media_group);
        template.set_variant(new.variant);
        template.set_download_mode(new.download_mode)?;
        self.templates.create(&template).await?;

        // An all-nodes download source (URL or Incus image) downloads onto
        // every node as a task; the template becomes usable there as soon as
        // the node accepts the download. A node that does not serve downloads
        // leaves the template pending for it. Dynamic Incus templates resolve
        // on each node and need no download.
        if template.source().is_download()
            && template.download_mode() == TemplateDownloadMode::AllNodes
        {
            let mut task = domain_operations::Task::queued(
                domain_operations::TaskId::new(),
                domain_operations::TaskType::TemplateDownload,
                domain_operations::TaskSubject::Template(template.id().as_uuid()),
                None,
                jiff::Timestamp::now(),
            );
            self.tasks.create(&task).await?;
            task.start(jiff::Timestamp::now())?;
            self.tasks.update(&task).await?;
            let nodes = self.nodes.list().await?;
            let gateway = Arc::clone(&self.gateway);
            let parity: &dyn NodeGatewayParity = gateway.as_ref();
            let mut confirmed = Vec::new();
            let mut failure = None;
            for node in nodes {
                match parity
                    .download_media(
                        node.id(),
                        "template",
                        template.name(),
                        template.name(),
                        template.source().location(),
                        template.source().kind(),
                        template.kind().as_str(),
                    )
                    .await
                {
                    Ok(()) => {
                        template.confirm_on(node.id());
                        self.templates.update(&template).await?;
                        confirmed.push(node.id().to_string());
                    }
                    Err(DomainError::Unsupported(_)) => {}
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                    }
                }
            }
            if let Some(error) = failure {
                task.fail(error.to_string(), jiff::Timestamp::now())?;
                self.tasks.update(&task).await?;
                return Err(error);
            }
            task.succeed(
                serde_json::json!({ "nodes": confirmed }),
                jiff::Timestamp::now(),
            )?;
            self.tasks.update(&task).await?;
        } else {
            let now = jiff::Timestamp::now();
            let mut task = domain_operations::Task::queued(
                domain_operations::TaskId::new(),
                domain_operations::TaskType::TemplateCreate,
                domain_operations::TaskSubject::Template(template.id().as_uuid()),
                None,
                now,
            );
            self.tasks.create(&task).await?;
            task.start(now)?;
            task.succeed(
                serde_json::json!({
                    "template": template.id().to_string(),
                    "download_mode": template.download_mode().as_str(),
                }),
                now,
            )?;
            self.tasks.update(&task).await?;
        }
        Ok(template)
    }

    /// Edit a template's metadata.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template and
    /// [`DomainError::Validation`] for a blank field.
    #[expect(
        clippy::too_many_arguments,
        reason = "editing a template takes its full metadata in one call"
    )]
    pub async fn edit_template(
        &self,
        id: TemplateId,
        name: String,
        description: String,
        distribution: String,
        version: String,
        architecture: Architecture,
        variant: String,
    ) -> Result<Template, DomainError> {
        let mut template = self
            .templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("template"))?;
        template.edit(
            name,
            description,
            distribution,
            version,
            architecture,
            variant,
        )?;
        self.templates.update(&template).await?;
        Ok(template)
    }

    /// Assign or clear a template's media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template.
    pub async fn set_template_media_group(
        &self,
        id: TemplateId,
        group: Option<MediaGroupId>,
    ) -> Result<Template, DomainError> {
        let mut template = self
            .templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("template"))?;
        template.set_media_group(group);
        self.templates.update(&template).await?;
        Ok(template)
    }

    /// Delete a template, refusing one in use unless `force` is set.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template and
    /// [`DomainError::Conflict`] when in use and not forced.
    pub async fn delete_template(
        &self,
        id: TemplateId,
        used_by: &[ServerId],
        force: bool,
    ) -> Result<(), DomainError> {
        let template = self
            .templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("template"))?;
        template.ensure_deletable(used_by, force)?;
        let name = template.name().to_owned();
        self.templates.delete(id).await?;
        self.remove_node_media("template", &name).await;
        Ok(())
    }

    /// Remove a deleted template or ISO from every node, best-effort: the
    /// panel's record is gone, so an unreachable node or a provider without
    /// media leaves the deletion intact and the node's copy to an
    /// administrator.
    async fn remove_node_media(&self, kind: &str, name: &str) {
        let Ok(nodes) = self.nodes.list().await else {
            return;
        };
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        for node in nodes {
            let _ = parity.delete_media(node.id(), kind, name).await;
        }
    }

    /// Record which templates and ISOs a node reports present.
    ///
    /// # Errors
    ///
    /// Propagates storage and gateway failures.
    pub async fn refresh_availability(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let entries = parity.list_media(node, "template").await?;
        for entry in entries {
            let Some(mut template) = self.templates.find_by_name(&entry.name).await? else {
                continue;
            };
            if entry.available {
                template.confirm_on(node);
            } else {
                template.remove_from(node);
            }
            self.templates.update(&template).await?;
        }

        let entries = parity.list_media(node, "iso").await?;
        for entry in entries {
            let isos = self.isos.list().await?;
            let Some(mut iso) = isos.into_iter().find(|iso| iso.name() == entry.name) else {
                continue;
            };
            if entry.available {
                iso.confirm_on(node, entry.size_bytes);
            }
            self.isos.update(&iso).await?;
        }

        Ok(())
    }

    /// Register an ISO in `pending`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub async fn create_iso(&self, new: NewIso) -> Result<Iso, DomainError> {
        let mut iso = Iso::new(
            IsoId::new(),
            new.name,
            new.source,
            new.distribution,
            new.architecture,
        )?;
        if let Some(owner) = new.owner {
            iso.assign_owner(owner);
        }
        iso.set_media_group(new.media_group);
        self.isos.create(&iso).await?;
        Ok(iso)
    }

    /// The ISOs a user may see.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_isos(
        &self,
        viewer: Option<UserId>,
        admin: bool,
    ) -> Result<Vec<Iso>, DomainError> {
        let isos = self.isos.list().await?;
        if admin {
            return Ok(isos);
        }
        let Some(viewer) = viewer else {
            return Ok(Vec::new());
        };
        let groups = self.groups_for(viewer).await?;
        Ok(isos
            .into_iter()
            .filter(|iso| iso.visible_to(viewer, &groups))
            .collect())
    }

    /// Delete an ISO, refusing one attached to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown ISO and
    /// [`DomainError::Conflict`] when attached.
    pub async fn delete_iso(&self, id: IsoId, attached_to: &[ServerId]) -> Result<(), DomainError> {
        let iso = self
            .isos
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("iso"))?;
        iso.ensure_deletable(attached_to)?;
        let name = iso.name().to_owned();
        self.isos.delete(id).await?;
        self.remove_node_media("iso", &name).await;
        Ok(())
    }

    /// Create a media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn create_group(&self, name: String) -> Result<MediaGroup, DomainError> {
        let group = MediaGroup::new(MediaGroupId::new(), name)?;
        self.groups.create(&group).await?;
        Ok(group)
    }

    /// Rename a media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group and
    /// [`DomainError::Validation`] when the name is blank.
    pub async fn update_group(
        &self,
        id: MediaGroupId,
        name: String,
    ) -> Result<MediaGroup, DomainError> {
        let mut group = self
            .groups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("media group"))?;
        group.rename(name)?;
        self.groups.update(&group).await?;
        Ok(group)
    }

    /// Every media group.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_groups(&self) -> Result<Vec<MediaGroup>, DomainError> {
        self.groups.list().await
    }

    /// Add a member to a media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn add_group_member(
        &self,
        id: MediaGroupId,
        user: UserId,
    ) -> Result<MediaGroup, DomainError> {
        let mut group = self
            .groups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("media group"))?;
        group.add_member(user);
        self.groups.update(&group).await?;
        Ok(group)
    }

    /// Delete a media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn delete_group(&self, id: MediaGroupId) -> Result<(), DomainError> {
        self.groups.delete(id).await
    }

    /// The groups a user belongs to.
    async fn groups_for(&self, user: UserId) -> Result<Vec<MediaGroupId>, DomainError> {
        Ok(self
            .groups
            .list()
            .await?
            .into_iter()
            .filter(|group| group.allows(user))
            .map(|group| group.id())
            .collect())
    }

    /// The set of template names available on a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn available_on(&self, node: NodeId) -> Result<BTreeSet<String>, DomainError> {
        Ok(self
            .templates
            .list_available_on(node)
            .await?
            .into_iter()
            .filter(|template| template.status() == &MediaStatus::Available)
            .map(|template| template.name().to_owned())
            .collect())
    }

    /// The operating system image catalog a node's provider publishes.
    ///
    /// Reads the curated Incus catalog filtered to the node's architecture and
    /// propagates node failures unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// the node's failure when the catalog cannot be read.
    pub async fn list_os_images(
        &self,
        node: NodeId,
    ) -> Result<Vec<domain_nodes::gateway::OsImage>, DomainError> {
        self.gateway.list_os_images(node).await
    }

    /// The groups a user belongs to, for visibility checks.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn user_groups(&self, user: UserId) -> Result<Vec<MediaGroupId>, DomainError> {
        self.groups_for(user).await
    }

    /// Find a template by identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template.
    pub async fn template(&self, id: TemplateId) -> Result<Template, DomainError> {
        self.templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("template"))
    }

    /// Find an ISO by identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown ISO.
    pub async fn iso(&self, id: IsoId) -> Result<Iso, DomainError> {
        self.isos
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("iso"))
    }
}
