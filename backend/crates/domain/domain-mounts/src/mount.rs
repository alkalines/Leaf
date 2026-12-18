//! Mounts: shared volumes, their validated paths, and their associations.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, NodeId, ServerId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! identifier {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(Uuid);

            impl $name {
                /// Generate a fresh identifier.
                #[must_use]
                pub fn new() -> Self {
                    Self(Uuid::now_v7())
                }

                /// Wrap an existing UUID.
                #[must_use]
                pub fn from_uuid(value: Uuid) -> Self {
                    Self(value)
                }

                /// The underlying UUID.
                #[must_use]
                pub fn as_uuid(&self) -> Uuid {
                    self.0
                }
            }

            impl Default for $name {
                fn default() -> Self {
                    Self::new()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(formatter, "{}", self.0)
                }
            }

            impl FromStr for $name {
                type Err = DomainError;

                fn from_str(text: &str) -> Result<Self, Self::Err> {
                    Uuid::parse_str(text).map(Self).map_err(|_| {
                        DomainError::validation(stringify!($name), "not a uuid")
                    })
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.0.serialize(serializer)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    Uuid::deserialize(deserializer).map(Self)
                }
            }
        )*
    };
}

identifier! {
    /// Identifier of a mount.
    MountId,
}

/// System paths no mount may use as its source or target.
pub const RESERVED_PATHS: &[&str] = &[
    "/", "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/root", "/run", "/sbin",
    "/sys", "/usr", "/var",
];

/// The server's own directory, which no mount target may cover.
pub const CONTAINER_HOME: &str = "/home/container";

/// A shared volume an administrator attaches to eggs, nodes, and servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mount {
    id: MountId,
    name: String,
    description: Option<String>,
    source: String,
    target: String,
    read_only: bool,
    user_mountable: bool,
    #[serde(default)]
    nodes: BTreeSet<NodeId>,
    #[serde(default)]
    eggs: BTreeSet<EggId>,
    #[serde(default)]
    servers: BTreeSet<ServerId>,
}

/// The server a mount applicability question is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountTarget {
    /// The server itself, for mounts attached directly to it.
    pub server: ServerId,
    /// The node hosting the server.
    pub node: NodeId,
    /// The egg the server runs, when it is a game server.
    pub egg: Option<EggId>,
}

/// A mount as the provider-facing server configuration renders it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedMount {
    /// The path on the node.
    pub source: String,
    /// The path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    pub read_only: bool,
}

impl Mount {
    /// Define a mount, validating its name and paths.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, a path is
    /// not absolute or contains traversal segments, or a path is reserved.
    pub fn new(
        id: MountId,
        name: String,
        description: Option<String>,
        source: &str,
        target: &str,
        read_only: bool,
        user_mountable: bool,
    ) -> Result<Self, DomainError> {
        let name = validate_name(name)?;
        let source = validate_path("source", source)?;
        let target = validate_target(target)?;
        Ok(Self {
            id,
            name,
            description: normalize_description(description),
            source,
            target,
            read_only,
            user_mountable,
            nodes: BTreeSet::new(),
            eggs: BTreeSet::new(),
            servers: BTreeSet::new(),
        })
    }

    /// The mount identifier.
    #[must_use]
    pub fn id(&self) -> MountId {
        self.id
    }

    /// The unique display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The source path on the node.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The target path inside the server.
    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    /// Whether the server mounts it read-only.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Whether a server user may attach it.
    #[must_use]
    pub fn user_mountable(&self) -> bool {
        self.user_mountable
    }

    /// The nodes the mount is restricted to; empty means every node.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// The eggs the mount is restricted to; empty means every egg.
    #[must_use]
    pub fn eggs(&self) -> &BTreeSet<EggId> {
        &self.eggs
    }

    /// The servers the mount is attached to directly.
    #[must_use]
    pub fn servers(&self) -> &BTreeSet<ServerId> {
        &self.servers
    }

    /// Replace the editable fields, validating them before assigning.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or an invalid path.
    pub fn update(
        &mut self,
        name: String,
        description: Option<String>,
        source: &str,
        target: &str,
        read_only: bool,
        user_mountable: bool,
    ) -> Result<(), DomainError> {
        let name = validate_name(name)?;
        let source = validate_path("source", source)?;
        let target = validate_target(target)?;
        self.name = name;
        self.description = normalize_description(description);
        self.source = source;
        self.target = target;
        self.read_only = read_only;
        self.user_mountable = user_mountable;
        Ok(())
    }

    /// Restrict the mount to a node.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Remove a node restriction.
    pub fn remove_node(&mut self, node: NodeId) {
        self.nodes.remove(&node);
    }

    /// Restrict the mount to an egg.
    pub fn add_egg(&mut self, egg: EggId) {
        self.eggs.insert(egg);
    }

    /// Remove an egg restriction.
    pub fn remove_egg(&mut self, egg: EggId) {
        self.eggs.remove(&egg);
    }

    /// Attach the mount to a server directly.
    pub fn add_server(&mut self, server: ServerId) {
        self.servers.insert(server);
    }

    /// Detach the mount from a server.
    pub fn remove_server(&mut self, server: ServerId) {
        self.servers.remove(&server);
    }

    /// Whether the mount applies to a server on `target`.
    ///
    /// A direct server attachment always applies. Otherwise the node filter
    /// (empty means every node) and the egg filter (empty means every egg) must
    /// both match.
    #[must_use]
    pub fn applies_to(&self, target: &MountTarget) -> bool {
        if self.servers.contains(&target.server) {
            return true;
        }
        let node_matches = self.nodes.is_empty() || self.nodes.contains(&target.node);
        let egg_matches =
            self.eggs.is_empty() || target.egg.is_some_and(|egg| self.eggs.contains(&egg));
        node_matches && egg_matches
    }

    /// Whether an actor restricted to `allowed_nodes` may see this mount.
    ///
    /// A node-restricted actor sees mounts restricted to their nodes and mounts
    /// with no node restriction.
    #[must_use]
    pub fn is_visible_to(&self, allowed_nodes: Option<&BTreeSet<NodeId>>) -> bool {
        match allowed_nodes {
            None => true,
            Some(allowed) => {
                self.nodes.is_empty() || self.nodes.iter().any(|node| allowed.contains(node))
            }
        }
    }
}

impl From<&Mount> for AppliedMount {
    fn from(mount: &Mount) -> Self {
        Self {
            source: mount.source.clone(),
            target: mount.target.clone(),
            read_only: mount.read_only,
        }
    }
}

fn validate_name(name: String) -> Result<String, DomainError> {
    if name.trim().is_empty() {
        return Err(DomainError::validation("name", "blank"));
    }
    Ok(name)
}

fn normalize_description(description: Option<String>) -> Option<String> {
    description.filter(|value| !value.trim().is_empty())
}

/// Validate and normalize a source path.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the path is not absolute, contains
/// traversal or empty segments, or covers a reserved path.
pub fn validate_source_path(path: &str) -> Result<String, DomainError> {
    validate_path("source", path)
}

/// Validate and normalize a target path, which additionally may not cover the
/// server's own directory.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the path is invalid, reserved, or
/// covers `/home/container`.
pub fn validate_target_path(path: &str) -> Result<String, DomainError> {
    validate_target(path)
}

fn validate_path(field: &'static str, path: &str) -> Result<String, DomainError> {
    let normalized = normalize_path(field, path)?;
    if is_reserved(&normalized) {
        return Err(DomainError::validation(field, "reserved path"));
    }
    Ok(normalized)
}

fn validate_target(path: &str) -> Result<String, DomainError> {
    let normalized = normalize_path("target", path)?;
    if is_reserved(&normalized) || covers(&normalized, CONTAINER_HOME) {
        return Err(DomainError::validation("target", "reserved path"));
    }
    Ok(normalized)
}

fn normalize_path(field: &'static str, path: &str) -> Result<String, DomainError> {
    if !path.starts_with('/') || path.contains('\0') {
        return Err(DomainError::validation(field, "must be an absolute path"));
    }
    let mut segments = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" => {}
            "." | ".." => {
                return Err(DomainError::validation(
                    field,
                    "must not contain relative segments",
                ));
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        return Ok("/".to_owned());
    }
    Ok(format!("/{}", segments.join("/")))
}

fn is_reserved(path: &str) -> bool {
    RESERVED_PATHS.iter().any(|reserved| covers(path, reserved))
}

fn covers(path: &str, prefix: &str) -> bool {
    if prefix == "/" {
        path == "/"
    } else {
        path == prefix || path.starts_with(&format!("{prefix}/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_slashes_are_normalized_away() {
        let created = Mount::new(
            MountId::new(),
            "shared".to_owned(),
            None,
            "/srv/shared/",
            "/mnt/shared/",
            false,
            false,
        )
        .expect("valid");
        assert_eq!(created.source(), "/srv/shared");
        assert_eq!(created.target(), "/mnt/shared");
    }
}
