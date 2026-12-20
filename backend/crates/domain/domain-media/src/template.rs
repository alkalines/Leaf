//! An OS template in the catalog.

use std::collections::{BTreeMap, BTreeSet};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::architecture::{Architecture, MediaSource, MediaStatus, TemplateFormat};
use crate::distribution::require_non_blank;
use crate::ids::{DistributionId, MediaGroupId, TemplateId};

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
    distribution_id: Option<DistributionId>,
    distribution: String,
    version: String,
    architecture: Architecture,
    format: TemplateFormat,
    /// The virtualization kind; payloads stored before the field existed are
    /// VM templates.
    #[serde(default)]
    kind: TemplateKind,
    source: MediaSource,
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
            distribution_id: None,
            distribution,
            version,
            architecture,
            format,
            kind,
            source,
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

    /// The distribution record it belongs to, when linked.
    #[must_use]
    pub fn distribution_id(&self) -> Option<DistributionId> {
        self.distribution_id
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

    /// Link the template to a distribution record.
    pub fn set_distribution_id(&mut self, distribution: Option<DistributionId>) {
        self.distribution_id = distribution;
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
    ) -> Result<(), DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("distribution", &distribution)?;
        require_non_blank("version", &version)?;

        self.name = name;
        self.description = description;
        self.distribution = distribution;
        self.version = version;
        self.architecture = architecture;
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
        self.enabled && self.available_on.contains(&node)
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
            )
            .expect_err("blank name");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "name"));
    }
}
