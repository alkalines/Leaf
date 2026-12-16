//! Media groups restrict which users see which templates and ISOs.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::distribution::require_non_blank;
use crate::ids::MediaGroupId;

/// A named set of templates and ISOs visible only to the listed users.
///
/// An empty member list means the group restricts nothing; a user sees media
/// in the group when they are a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaGroup {
    id: MediaGroupId,
    name: String,
    members: std::collections::BTreeSet<UserId>,
}

impl MediaGroup {
    /// Create an empty media group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(id: MediaGroupId, name: String) -> Result<Self, DomainError> {
        require_non_blank("name", &name)?;

        Ok(Self {
            id,
            name,
            members: std::collections::BTreeSet::new(),
        })
    }

    /// The group identifier.
    #[must_use]
    pub fn id(&self) -> MediaGroupId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The users allowed to see media in the group.
    #[must_use]
    pub fn members(&self) -> &std::collections::BTreeSet<UserId> {
        &self.members
    }

    /// Add a member.
    pub fn add_member(&mut self, user: UserId) {
        self.members.insert(user);
    }

    /// Remove a member, reporting whether it was present.
    pub fn remove_member(&mut self, user: UserId) -> bool {
        self.members.remove(&user)
    }

    /// Whether a user may see media in this group.
    #[must_use]
    pub fn allows(&self, user: UserId) -> bool {
        self.members.contains(&user)
    }

    /// Rename the group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        require_non_blank("name", &name)?;
        self.name = name;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn membership_controls_visibility() {
        let member = UserId::new();
        let stranger = UserId::new();
        let mut group = MediaGroup::new(MediaGroupId::new(), "staff".to_owned()).expect("valid");

        assert!(!group.allows(member));
        group.add_member(member);
        assert!(group.allows(member));
        assert!(!group.allows(stranger));

        assert!(group.remove_member(member));
        assert!(!group.remove_member(member));
    }

    #[test]
    fn blank_name_is_rejected() {
        assert!(MediaGroup::new(MediaGroupId::new(), " ".to_owned()).is_err());
    }
}
