//! An ISO image in the library.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::architecture::{Architecture, MediaSource, MediaStatus};
use crate::distribution::require_non_blank;
use crate::ids::{IsoId, MediaGroupId};

/// An ISO image attached to servers' CD-ROM slots.
///
/// A personal ISO belongs to the user who added it and is usable only by that
/// user; a library ISO is visible to every user allowed by its media group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Iso {
    id: IsoId,
    name: String,
    source: MediaSource,
    distribution: String,
    architecture: Architecture,
    media_group: Option<MediaGroupId>,
    status: MediaStatus,
    owner: Option<UserId>,
    size_bytes: u64,
    available_on: std::collections::BTreeSet<NodeId>,
}

impl Iso {
    /// Build an ISO in [`MediaStatus::Pending`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or distribution is
    /// blank.
    pub fn new(
        id: IsoId,
        name: String,
        source: MediaSource,
        distribution: String,
        architecture: Architecture,
    ) -> Result<Self, DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("distribution", &distribution)?;

        Ok(Self {
            id,
            name,
            source,
            distribution,
            architecture,
            media_group: None,
            status: MediaStatus::Pending,
            owner: None,
            size_bytes: 0,
            available_on: std::collections::BTreeSet::new(),
        })
    }

    /// The ISO identifier.
    #[must_use]
    pub fn id(&self) -> IsoId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the ISO comes from.
    #[must_use]
    pub fn source(&self) -> &MediaSource {
        &self.source
    }

    /// The distribution name.
    #[must_use]
    pub fn distribution(&self) -> &str {
        &self.distribution
    }

    /// The CPU architecture.
    #[must_use]
    pub fn architecture(&self) -> Architecture {
        self.architecture
    }

    /// The media group restricting visibility, when any.
    #[must_use]
    pub fn media_group(&self) -> Option<MediaGroupId> {
        self.media_group
    }

    /// The download state.
    #[must_use]
    pub fn status(&self) -> &MediaStatus {
        &self.status
    }

    /// The user who owns a personal ISO, if any.
    #[must_use]
    pub fn owner(&self) -> Option<UserId> {
        self.owner
    }

    /// The size in bytes once known.
    #[must_use]
    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    /// Whether this is a personal ISO.
    #[must_use]
    pub fn is_personal(&self) -> bool {
        self.owner.is_some()
    }

    /// Make the ISO personal to `owner`.
    pub fn assign_owner(&mut self, owner: UserId) {
        self.owner = Some(owner);
    }

    /// Place the ISO in a media group, or make it public.
    pub fn set_media_group(&mut self, group: Option<MediaGroupId>) {
        self.media_group = group;
    }

    /// Record the downloaded size.
    pub fn set_size_bytes(&mut self, size_bytes: u64) {
        self.size_bytes = size_bytes;
    }

    /// Edit the ISO metadata.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub fn edit(&mut self, name: String, distribution: String) -> Result<(), DomainError> {
        require_non_blank("name", &name)?;
        require_non_blank("distribution", &distribution)?;

        self.name = name;
        self.distribution = distribution;
        Ok(())
    }

    /// Mark the download as running.
    pub fn mark_downloading(&mut self) {
        self.status = MediaStatus::Downloading;
    }

    /// Record a node's copy as available.
    pub fn confirm_on(&mut self, node: NodeId, size_bytes: u64) {
        self.available_on.insert(node);
        self.size_bytes = size_bytes;
        self.status = MediaStatus::Available;
    }

    /// Mark the download as failed with a reason.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.status = MediaStatus::Failed(reason.into());
    }

    /// Whether a node reported the ISO present.
    #[must_use]
    pub fn is_available_on(&self, node: NodeId) -> bool {
        self.available_on.contains(&node)
    }

    /// Whether a user may see the ISO, given the groups they belong to.
    #[must_use]
    pub fn visible_to(&self, user: UserId, user_groups: &[MediaGroupId]) -> bool {
        if let Some(owner) = self.owner {
            return owner == user;
        }

        match self.media_group {
            None => true,
            Some(group) => user_groups.contains(&group),
        }
    }

    /// Refuse deleting the ISO while a server has it attached.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when attached to a server.
    pub fn ensure_deletable(&self, attached_to: &[ServerId]) -> Result<(), DomainError> {
        if !attached_to.is_empty() {
            return Err(DomainError::conflict(
                "the iso is attached to a server and cannot be deleted",
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso() -> Iso {
        Iso::new(
            IsoId::new(),
            "debian-13.iso".to_owned(),
            MediaSource::url("https://example.test/debian.iso".to_owned()).expect("valid url"),
            "Debian".to_owned(),
            Architecture::X86_64,
        )
        .expect("valid iso")
    }

    #[test]
    fn download_marks_available_on_confirm() {
        let mut iso = iso();
        let node = NodeId::new();

        iso.mark_downloading();
        assert_eq!(iso.status(), &MediaStatus::Downloading);
        iso.confirm_on(node, 1_024);
        assert_eq!(iso.status(), &MediaStatus::Available);
        assert_eq!(iso.size_bytes(), 1_024);
        assert!(iso.is_available_on(node));
    }

    #[test]
    fn personal_iso_is_visible_only_to_its_owner() {
        let mut iso = iso();
        let owner = UserId::new();
        let stranger = UserId::new();

        iso.assign_owner(owner);

        assert!(iso.visible_to(owner, &[]));
        assert!(!iso.visible_to(stranger, &[]));
    }

    #[test]
    fn media_group_restricts_library_visibility() {
        let mut iso = iso();
        let group = MediaGroupId::new();
        let other = MediaGroupId::new();
        let user = UserId::new();

        iso.set_media_group(Some(group));
        assert!(iso.visible_to(user, &[group]));
        assert!(!iso.visible_to(user, &[other]));
    }

    #[test]
    fn attached_iso_cannot_be_deleted() {
        let iso = iso();
        let server = ServerId::new();

        let error = iso
            .ensure_deletable(&[server])
            .expect_err("attached to a server");
        assert!(matches!(error, DomainError::Conflict(_)));
        iso.ensure_deletable(&[]).expect("detached iso");
    }

    #[test]
    fn blank_name_is_rejected() {
        assert!(
            Iso::new(
                IsoId::new(),
                " ".to_owned(),
                MediaSource::file("/a.iso".to_owned()).expect("valid"),
                "Debian".to_owned(),
                Architecture::X86_64,
            )
            .is_err()
        );
    }
}
