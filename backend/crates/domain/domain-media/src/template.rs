//! An OS template in the catalog.

use std::collections::{BTreeMap, BTreeSet};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::architecture::{Architecture, MediaSource, MediaStatus, TemplateFormat};
use crate::ids::{MediaGroupId, TemplateId};
use crate::require_non_blank;

/// The virtualization kind a template serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    /// Virtual machine disk images.
    #[default]
    Vm,
    /// Container root filesystems.
    Container,
}

impl TemplateKind {
    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vm => "vm",
            Self::Container => "container",
        }
    }
}

impl std::fmt::Display for TemplateKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for TemplateKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "vm" => Ok(Self::Vm),
            "container" => Ok(Self::Container),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown template kind `{other}`"),
            )),
        }
    }
}

/// How a template image is made available to nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TemplateDownloadMode {
    /// Download the image onto every node when the template is created.
    #[default]
    AllNodes,
    /// Resolve the image reference from each node's Incus catalog on demand.
    Dynamic,
}

impl TemplateDownloadMode {
    /// The wire form of the download mode.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AllNodes => "all_nodes",
            Self::Dynamic => "dynamic",
        }
    }
}

impl std::fmt::Display for TemplateDownloadMode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for TemplateDownloadMode {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "all_nodes" => Ok(Self::AllNodes),
            "dynamic" => Ok(Self::Dynamic),
            other => Err(DomainError::validation(
                "download_mode",
                format!("unknown download mode `{other}`"),
            )),
        }
    }
}

/// An OS template used to create and rebuild servers.
///
/// Availability is tracked per node: a template is usable on a node once the
/// node reports it present. A template used by a server or referenced by a
/// node's copy cannot be deleted unless the caller forces it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    id: TemplateId,
    name: String,
    description: String,
    distribution: String,
    version: String,
    /// The image variant, empty when the distribution has only one.
    #[serde(default)]
    variant: String,
    architecture: Architecture,
    format: TemplateFormat,
    /// The virtualization kind; payloads stored before the field existed are
    /// VM templates.
    #[serde(default)]
    kind: TemplateKind,
    source: MediaSource,
    /// How the image is made available to nodes; payloads stored before the
    /// field existed download to every node.
    #[serde(default)]
    download_mode: TemplateDownloadMode,
    media_group: Option<MediaGroupId>,
    status: MediaStatus,
    enabled: bool,
    created_by: Option<UserId>,
    available_on: BTreeSet<NodeId>,
}

impl Template {
    /// Build a template in [`MediaStatus::Pending`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name, distribution, or
    /// version is blank.
    #[expect(
        clippy::too_many_arguments,
        reason = "a template constructor takes its identity, metadata, format, kind, and source in one call"
    )]
    pub fn new(
        id: TemplateId,
        name: String,
        distribution: String,
        version: String,
        architecture: Architecture,
        format: TemplateFormat,
        kind: TemplateKind,
        source: MediaSource,
    ) -> Result<Self, DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("distribution", &distribution)?;
        require_non_blank("version", &version)?;

        Ok(Self {
            id,
            name,
            description: String::new(),
            distribution,
            version,
            variant: String::new(),
            architecture,
            format,
            kind,
            source,
            download_mode: TemplateDownloadMode::AllNodes,
            media_group: None,
            status: MediaStatus::Pending,
            enabled: true,
            created_by: None,
            available_on: BTreeSet::new(),
        })
    }

    /// The template identifier.
    #[must_use]
    pub fn id(&self) -> TemplateId {
        self.id
    }

    /// The template name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The distribution name.
    #[must_use]
    pub fn distribution(&self) -> &str {
        &self.distribution
    }

    /// The distribution version.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The image variant.
    #[must_use]
    pub fn variant(&self) -> &str {
        &self.variant
    }

    /// The Incus image alias when the source is an Incus image.
    #[must_use]
    pub fn alias(&self) -> Option<&str> {
        match &self.source {
            MediaSource::Incus(alias) => Some(alias),
            MediaSource::Url(_) | MediaSource::File(_) => None,
        }
    }

    /// The CPU architecture.
    #[must_use]
    pub fn architecture(&self) -> Architecture {
        self.architecture
    }

    /// The image format.
    #[must_use]
    pub fn format(&self) -> TemplateFormat {
        self.format
    }

    /// The virtualization kind the template serves.
    #[must_use]
    pub fn kind(&self) -> TemplateKind {
        self.kind
    }

    /// Where the image comes from.
    #[must_use]
    pub fn source(&self) -> &MediaSource {
        &self.source
    }

    /// The media group restricting visibility, when any.
    #[must_use]
    pub fn media_group(&self) -> Option<MediaGroupId> {
        self.media_group
    }

    /// The download or availability state.
    #[must_use]
    pub fn status(&self) -> &MediaStatus {
        &self.status
    }

    /// Whether users may select the template.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The nodes that reported the template present.
    #[must_use]
    pub fn available_on(&self) -> &BTreeSet<NodeId> {
        &self.available_on
    }

    /// Replace the image variant.
    pub fn set_variant(&mut self, variant: String) {
        self.variant = variant;
    }

    /// Replace the description.
    pub fn set_description(&mut self, description: String) {
        self.description = description;
    }

    /// Place the template in a media group, or make it public.
    pub fn set_media_group(&mut self, group: Option<MediaGroupId>) {
        self.media_group = group;
    }

    /// Enable or disable the template for users.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Edit the template metadata.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub fn edit(
        &mut self,
        name: String,
        description: String,
        distribution: String,
        version: String,
        architecture: Architecture,
        variant: String,
    ) -> Result<(), DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("distribution", &distribution)?;
        require_non_blank("version", &version)?;

        self.name = name;
        self.description = description;
        self.distribution = distribution;
        self.version = version;
        self.architecture = architecture;
        self.set_variant(variant);
        Ok(())
    }

    /// Record that a node confirmed the template present.
    pub fn confirm_on(&mut self, node: NodeId) {
        self.available_on.insert(node);
        self.status = MediaStatus::Available;
    }

    /// Remove a node's copy from the availability set.
    pub fn remove_from(&mut self, node: NodeId) {
        self.available_on.remove(&node);
    }

    /// Mark a download as running.
    pub fn mark_downloading(&mut self) {
        self.status = MediaStatus::Downloading;
    }

    /// Mark the download or snapshot as failed with a reason.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.status = MediaStatus::Failed(reason.into());
    }

    /// Whether the template can be used to create a server on `node`.
    #[must_use]
    pub fn is_available_on(&self, node: NodeId) -> bool {
        self.enabled
            && (self.download_mode == TemplateDownloadMode::Dynamic
                || self.available_on.contains(&node))
    }

    /// How the template image is made available to nodes.
    #[must_use]
    pub fn download_mode(&self) -> TemplateDownloadMode {
        self.download_mode
    }

    /// Change how the template image is made available to nodes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `Dynamic` is requested for a
    /// source that is not an Incus image.
    pub fn set_download_mode(&mut self, mode: TemplateDownloadMode) -> Result<(), DomainError> {
        if mode == TemplateDownloadMode::Dynamic && !matches!(self.source, MediaSource::Incus(_)) {
            return Err(DomainError::validation(
                "download_mode",
                "dynamic requires an Incus image source",
            ));
        }
        self.download_mode = mode;
        if mode == TemplateDownloadMode::Dynamic && self.status == MediaStatus::Pending {
            self.status = MediaStatus::Available;
        }
        Ok(())
    }

    /// The image reference a server created from this template uses.
    ///
    /// A dynamic Incus template resolves to the node's catalog alias, prefixed
    /// with `images:` unless the alias already names its remote. Other
    /// templates use the template name recorded on the server.
    #[must_use]
    pub fn image_reference(&self) -> String {
        if self.download_mode == TemplateDownloadMode::Dynamic
            && let MediaSource::Incus(alias) = &self.source
        {
            return if alias.contains(':') {
                alias.clone()
            } else {
                format!("images:{alias}")
            };
        }
        self.name.clone()
    }

    /// Whether a user may see the template, given the groups they belong to.
    ///
    /// A template with no media group is visible to every user; a grouped
    /// template is visible only to users in one of the groups.
    #[must_use]
    pub fn visible_to(&self, user_groups: &[MediaGroupId]) -> bool {
        match self.media_group {
            None => true,
            Some(group) => user_groups.contains(&group),
        }
    }

    /// Refuse deleting the template while a server uses it, unless forced.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when in use and not forced.
    pub fn ensure_deletable(&self, used_by: &[ServerId], force: bool) -> Result<(), DomainError> {
        if !used_by.is_empty() && !force {
            return Err(DomainError::conflict(
                "the template is used by a server; pass force to delete it",
            ));
        }

        Ok(())
    }
}

/// The catalog view of a template, with node availability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSummary {
    /// The template record.
    pub template: Template,
    /// Node availability, keyed by node id with the node's reported copy state.
    pub availability: BTreeMap<NodeId, bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> Template {
        Template::new(
            TemplateId::new(),
            "Ubuntu 26.04".to_owned(),
            "Ubuntu".to_owned(),
            "26.04".to_owned(),
            Architecture::X86_64,
            TemplateFormat::Qcow2,
            TemplateKind::Vm,
            MediaSource::url("https://example.test/ubuntu.qcow2".to_owned()).expect("valid url"),
        )
        .expect("valid template")
    }

    #[test]
    fn template_kind_parses_and_defaults_to_vm() {
        assert_eq!("vm".parse::<TemplateKind>().expect("vm"), TemplateKind::Vm);
        assert_eq!(
            "container".parse::<TemplateKind>().expect("container"),
            TemplateKind::Container
        );
        assert!("gpu".parse::<TemplateKind>().is_err());

        let template = template();
        assert_eq!(template.kind(), TemplateKind::Vm);

        let mut payload = serde_json::to_value(&template).expect("json");
        payload.as_object_mut().expect("object").remove("kind");
        let legacy: Template = serde_json::from_value(payload).expect("legacy payload");
        assert_eq!(legacy.kind(), TemplateKind::Vm);
    }

    #[test]
    fn legacy_payload_without_variant_decodes_with_empty_variant() {
        let mut payload = serde_json::to_value(template()).expect("json");
        payload.as_object_mut().expect("object").remove("variant");
        let legacy: Template = serde_json::from_value(payload).expect("legacy payload");
        assert_eq!(legacy.variant(), "");
    }

    #[test]
    fn new_template_is_pending_and_unavailable() {
        let template = template();

        assert_eq!(template.status(), &MediaStatus::Pending);
        assert!(template.is_enabled());
        assert!(!template.is_available_on(NodeId::new()));
    }

    #[test]
    fn confirming_on_a_node_makes_it_available() {
        let mut template = template();
        let node = NodeId::new();

        template.confirm_on(node);

        assert!(template.is_available_on(node));
        assert_eq!(template.status(), &MediaStatus::Available);
        assert!(!template.is_available_on(NodeId::new()));
    }

    #[test]
    fn snapshot_failure_records_the_reason() {
        let mut template = template();

        template.mark_failed("snapshot refused");

        assert_eq!(
            template.status(),
            &MediaStatus::Failed("snapshot refused".to_owned())
        );
    }

    #[test]
    fn media_group_restricts_visibility() {
        let mut template = template();
        let group = MediaGroupId::new();
        let other = MediaGroupId::new();

        assert!(template.visible_to(&[]));
        template.set_media_group(Some(group));
        assert!(template.visible_to(&[group]));
        assert!(!template.visible_to(&[other]));
        assert!(!template.visible_to(&[]));
    }

    #[test]
    fn delete_is_refused_when_in_use_unless_forced() {
        let template = template();
        let server = ServerId::new();

        let error = template
            .ensure_deletable(&[server], false)
            .expect_err("used by a server");
        assert!(matches!(error, DomainError::Conflict(_)));
        template
            .ensure_deletable(&[server], true)
            .expect("forced delete");
        template.ensure_deletable(&[], false).expect("unused");
    }

    #[test]
    fn editing_validates_required_fields() {
        let mut_template = &mut template();
        let error = mut_template
            .edit(
                " ".to_owned(),
                String::new(),
                "Ubuntu".to_owned(),
                "26.04".to_owned(),
                Architecture::X86_64,
                String::new(),
            )
            .expect_err("blank name");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "name"));
    }

    #[test]
    fn incus_source_carries_variant_and_alias() {
        let mut incus_template = Template::new(
            TemplateId::new(),
            "debian-12".to_owned(),
            "debian".to_owned(),
            "12".to_owned(),
            Architecture::X86_64,
            TemplateFormat::Qcow2,
            TemplateKind::Vm,
            MediaSource::incus("images:debian/12/cloud".to_owned()).expect("valid alias"),
        )
        .expect("valid template");
        incus_template.set_variant("cloud".to_owned());

        assert_eq!(incus_template.variant(), "cloud");
        assert_eq!(incus_template.alias(), Some("images:debian/12/cloud"));

        let mut url_template = template();
        url_template.set_variant("cloud".to_owned());
        assert_eq!(url_template.variant(), "cloud");
        assert_eq!(url_template.alias(), None);
    }

    #[test]
    fn download_mode_parses_and_defaults_to_all_nodes() {
        assert_eq!(
            "all_nodes"
                .parse::<TemplateDownloadMode>()
                .expect("all nodes"),
            TemplateDownloadMode::AllNodes
        );
        assert_eq!(
            "dynamic".parse::<TemplateDownloadMode>().expect("dynamic"),
            TemplateDownloadMode::Dynamic
        );
        assert!("sometimes".parse::<TemplateDownloadMode>().is_err());
        assert_eq!(
            TemplateDownloadMode::default(),
            TemplateDownloadMode::AllNodes
        );
        assert_eq!(TemplateDownloadMode::AllNodes.to_string(), "all_nodes");
        assert_eq!(TemplateDownloadMode::Dynamic.to_string(), "dynamic");

        let template = template();
        assert_eq!(template.download_mode(), TemplateDownloadMode::AllNodes);

        let mut payload = serde_json::to_value(&template).expect("json");
        payload
            .as_object_mut()
            .expect("object")
            .remove("download_mode");
        let legacy: Template = serde_json::from_value(payload).expect("legacy payload");
        assert_eq!(legacy.download_mode(), TemplateDownloadMode::AllNodes);
    }

    #[test]
    fn dynamic_mode_requires_an_incus_source_and_makes_the_template_available() {
        let mut url_template = template();
        let error = url_template
            .set_download_mode(TemplateDownloadMode::Dynamic)
            .expect_err("url source cannot be dynamic");
        assert!(matches!(
            error,
            DomainError::Validation { field, .. } if field == "download_mode"
        ));
        assert_eq!(url_template.download_mode(), TemplateDownloadMode::AllNodes);

        let mut incus_template = Template::new(
            TemplateId::new(),
            "debian-12-cloud".to_owned(),
            "debian".to_owned(),
            "12".to_owned(),
            Architecture::X86_64,
            TemplateFormat::Qcow2,
            TemplateKind::Vm,
            MediaSource::incus("debian/12/cloud".to_owned()).expect("valid alias"),
        )
        .expect("valid template");
        incus_template
            .set_download_mode(TemplateDownloadMode::Dynamic)
            .expect("incus source accepts dynamic");

        assert_eq!(incus_template.status(), &MediaStatus::Available);
        assert!(incus_template.is_available_on(NodeId::new()));
        assert_eq!(incus_template.image_reference(), "images:debian/12/cloud");
    }

    #[test]
    fn image_reference_keeps_a_remote_prefixed_alias_and_uses_the_name_otherwise() {
        let mut prefixed = Template::new(
            TemplateId::new(),
            "debian-12".to_owned(),
            "debian".to_owned(),
            "12".to_owned(),
            Architecture::X86_64,
            TemplateFormat::Qcow2,
            TemplateKind::Vm,
            MediaSource::incus("images:debian/12/cloud".to_owned()).expect("valid alias"),
        )
        .expect("valid template");
        prefixed
            .set_download_mode(TemplateDownloadMode::Dynamic)
            .expect("incus source accepts dynamic");
        assert_eq!(prefixed.image_reference(), "images:debian/12/cloud");

        let mut all_nodes = template();
        assert_eq!(all_nodes.image_reference(), "Ubuntu 26.04");
        all_nodes
            .set_download_mode(TemplateDownloadMode::AllNodes)
            .expect("all nodes accepts any source");
        assert_eq!(all_nodes.image_reference(), "Ubuntu 26.04");
    }
}
