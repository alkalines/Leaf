//! MCP configuration: the global switch and the per-key tool allowlist.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

/// The panel's MCP server configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct McpSettings {
    enabled: bool,
    keys: Vec<McpKey>,
}

impl McpSettings {
    /// Whether the MCP server accepts calls.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the MCP server globally.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Every key.
    #[must_use]
    pub fn keys(&self) -> &[McpKey] {
        &self.keys
    }

    /// Find a key by its id.
    #[must_use]
    pub fn key(&self, key_id: &str) -> Option<&McpKey> {
        self.keys.iter().find(|key| key.key_id() == key_id)
    }

    /// Store a new key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the key id already exists.
    pub fn add_key(&mut self, key: McpKey) -> Result<(), DomainError> {
        if self
            .keys
            .iter()
            .any(|stored| stored.key_id() == key.key_id())
        {
            return Err(DomainError::conflict("mcp key already exists"));
        }
        self.keys.push(key);
        Ok(())
    }

    /// Replace a key's allowlist and secret hash.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown key.
    pub fn replace_key(&mut self, key: McpKey) -> Result<(), DomainError> {
        let stored = self
            .keys
            .iter_mut()
            .find(|stored| stored.key_id() == key.key_id())
            .ok_or_else(|| DomainError::not_found("mcp key"))?;
        *stored = key;
        Ok(())
    }

    /// Revoke a key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown key.
    pub fn revoke_key(&mut self, key_id: &str) -> Result<McpKey, DomainError> {
        let key = self
            .keys
            .iter_mut()
            .find(|stored| stored.key_id() == key_id)
            .ok_or_else(|| DomainError::not_found("mcp key"))?;
        key.revoked = true;
        Ok(key.clone())
    }

    /// Authorize a tool call made with a key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when MCP is disabled,
    /// [`DomainError::Forbidden`] for an unknown, revoked, or unlisted key,
    /// and [`DomainError::Validation`] with `not allowed` when the tool is not
    /// in the key's allowlist.
    pub fn authorize_tool(&self, key_id: &str, tool: &str) -> Result<(), DomainError> {
        if !self.enabled {
            return Err(DomainError::conflict("the MCP server is disabled"));
        }
        let key = self
            .keys
            .iter()
            .find(|stored| stored.key_id() == key_id && !stored.revoked)
            .ok_or(DomainError::Forbidden)?;
        if !key.allows(tool) {
            return Err(DomainError::validation(
                "tool",
                format!("tool `{tool}` is not allowed for this MCP key"),
            ));
        }
        Ok(())
    }
}

/// One MCP key with the tools it may call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpKey {
    key_id: String,
    secret_hash: String,
    owner: UserId,
    tools: BTreeSet<String>,
    revoked: bool,
}

impl McpKey {
    /// Build a key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key id or hash is blank or
    /// the tool list is empty.
    pub fn new(
        key_id: String,
        secret_hash: String,
        owner: UserId,
        tools: impl IntoIterator<Item = String>,
    ) -> Result<Self, DomainError> {
        if key_id.trim().is_empty() {
            return Err(DomainError::validation("key_id", "blank"));
        }
        if secret_hash.trim().is_empty() {
            return Err(DomainError::validation("secret_hash", "blank"));
        }
        let tools: BTreeSet<String> = tools.into_iter().collect();
        if tools.is_empty() {
            return Err(DomainError::validation(
                "tools",
                "an MCP key needs at least one allowed tool",
            ));
        }
        Ok(Self {
            key_id,
            secret_hash,
            owner,
            tools,
            revoked: false,
        })
    }

    /// The public key id.
    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// The hashed secret; never returned by reads.
    #[must_use]
    pub fn secret_hash(&self) -> &str {
        &self.secret_hash
    }

    /// The owner of the key.
    #[must_use]
    pub fn owner(&self) -> UserId {
        self.owner
    }

    /// The allowed tools.
    #[must_use]
    pub fn tools(&self) -> &BTreeSet<String> {
        &self.tools
    }

    /// Whether the key was revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// Whether the key may call a tool.
    #[must_use]
    pub fn allows(&self, tool: &str) -> bool {
        !self.revoked && self.tools.contains(tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tools: &[&str]) -> McpKey {
        McpKey::new(
            "key-1".to_owned(),
            "hash".to_owned(),
            UserId::new(),
            tools.iter().map(|tool| (*tool).to_owned()),
        )
        .expect("valid key")
    }

    #[test]
    fn an_unlisted_tool_is_refused_with_an_explicit_error() {
        let mut settings = McpSettings::default();
        settings.set_enabled(true);
        settings.add_key(key(&["list_servers"])).expect("added");

        settings
            .authorize_tool("key-1", "list_servers")
            .expect("allowed");
        let error = settings
            .authorize_tool("key-1", "delete_server")
            .expect_err("not listed");
        assert!(error.to_string().contains("not allowed"), "{error}");
    }

    #[test]
    fn a_disabled_server_refuses_every_key() {
        let mut settings = McpSettings::default();
        settings.add_key(key(&["list_servers"])).expect("added");
        let error = settings
            .authorize_tool("key-1", "list_servers")
            .expect_err("disabled");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn a_revoked_key_is_refused() {
        let mut settings = McpSettings::default();
        settings.set_enabled(true);
        settings.add_key(key(&["list_servers"])).expect("added");
        settings.revoke_key("key-1").expect("revoked");
        assert!(settings.authorize_tool("key-1", "list_servers").is_err());
    }
}
