//! The executor's typed desired-state protocol.
//!
//! Requests are typed firewall operations. There is no field that carries nft
//! script text: unknown fields such as `script` fail deserialization, and the
//! explicit [`ExecutorRequest::RawScript`] envelope exists only so the
//! executor can refuse it with a validation error.

use std::net::{Ipv4Addr, Ipv6Addr};

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallState, InstanceFirewallTarget,
    Ipv6Prefix, ValidatedRule, validate_mapping,
};
use agent_core::kind::InstanceKind;
use agent_core::network::FirewallRuleSpec;
use nft_firewall::{FirewallState, validate_uplink};
use serde::{Deserialize, Serialize};

use crate::service::{ExecutorError, ExecutorStatus};

/// Upper bound on instances in one desired-state document.
pub const MAX_INSTANCES: usize = 1024;
/// Upper bound on rules per instance; rules apply in the order listed.
pub const MAX_RULES_PER_INSTANCE: usize = 256;
/// Upper bound on a provider identifier, in bytes.
pub const MAX_PROVIDER_ID_BYTES: usize = 128;

/// One request to the firewall executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExecutorRequest {
    /// Replace the whole firewall with a validated desired state.
    ApplyDesired(FirewallDesiredState),
    /// Enable filtering for one instance and replace its rules.
    ApplyInstance(ApplyInstanceRequest),
    /// Remove one instance's firewall entry.
    RemoveInstance(InstanceTargetSpec),
    /// Read one instance's firewall state.
    GetState(InstanceTargetSpec),
    /// Add or replace a dynamic port mapping.
    AddMapping(AddMappingRequest),
    /// Remove a dynamic port mapping.
    RemoveMapping(RemoveMappingRequest),
    /// Find the instance that owns a private address.
    FindInstance(FindInstanceRequest),
    /// Read the executor's enforcement status.
    Status,
    /// Raw nft script text; always refused.
    RawScript(RawScriptRequest),
}

/// One response from the firewall executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ExecutorResponse {
    /// A desired state or instance apply succeeded.
    Applied {
        /// The status after the apply.
        status: ExecutorStatus,
    },
    /// A removal succeeded.
    Done,
    /// One instance's firewall state.
    State {
        /// The instance firewall state.
        state: InstanceFirewallState,
    },
    /// A dynamic mapping was added.
    Mapping {
        /// The active mapping.
        mapping: DynamicMapping,
    },
    /// The executor status.
    Status {
        /// The executor status.
        status: ExecutorStatus,
    },
    /// The instance that owns a private address, when one exists.
    Instance {
        /// The matching instance firewall state.
        instance: Option<InstanceFirewallState>,
    },
    /// The request was refused.
    Error {
        /// The structured refusal.
        error: ExecutorError,
    },
}

/// A complete desired firewall state for the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallDesiredState {
    /// The egress interface used for source NAT.
    pub uplink: String,
    /// Every instance the firewall should contain.
    #[serde(default)]
    pub instances: Vec<DesiredInstance>,
}

impl FirewallDesiredState {
    /// Validate this document and build the complete firewall state to apply.
    ///
    /// Rules are validated in the order listed; the renderer emits deny rules
    /// ahead of allow rules so a deny always wins.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] naming the first invalid field.
    pub fn build_state(&self, now_unix_ms: u64) -> Result<FirewallState, ExecutorError> {
        validate_uplink(&self.uplink).map_err(ExecutorError::from_domain)?;
        if self.instances.len() > MAX_INSTANCES {
            return Err(ExecutorError::Validation {
                field: "instances".to_owned(),
                reason: format!("more than {MAX_INSTANCES} instances"),
            });
        }

        let mut state = FirewallState::new();
        for instance in &self.instances {
            let target = instance.target.to_target()?;
            if state.instances.contains_key(&target.provider_id) {
                return Err(ExecutorError::Validation {
                    field: "provider_id".to_owned(),
                    reason: format!("duplicate instance `{}`", target.provider_id),
                });
            }
            if instance.bypass && (!instance.rules.is_empty() || !instance.mappings.is_empty()) {
                return Err(ExecutorError::Validation {
                    field: "bypass".to_owned(),
                    reason: "a bypassed instance cannot carry rules or dynamic mappings".to_owned(),
                });
            }

            let rules: Vec<FirewallRuleSpec> =
                instance.rules.iter().map(DesiredRule::to_spec).collect();
            validate_rules(&rules)?;
            let mut entry = state
                .entry_for(&target, &rules)
                .map_err(ExecutorError::from_domain)?;
            if instance.bypass {
                entry.enabled = false;
                entry.rules.clear();
                entry.mappings.clear();
            } else {
                if !instance.mappings.is_empty() && target.public_ip.is_none() {
                    return Err(ExecutorError::Validation {
                        field: "public_ip".to_owned(),
                        reason: "a dynamic mapping needs a public IPv4 address".to_owned(),
                    });
                }
                for mapping in &instance.mappings {
                    let validated = mapping.validate(now_unix_ms)?;
                    if entry.mappings.iter().any(|existing| {
                        existing.protocol == validated.protocol
                            && existing.public_port == validated.public_port
                    }) {
                        return Err(ExecutorError::Validation {
                            field: "mappings".to_owned(),
                            reason: format!(
                                "duplicate mapping for {} port {}",
                                validated.protocol, validated.public_port
                            ),
                        });
                    }
                    entry.mappings.push(validated);
                }
            }
            state.instances.insert(target.provider_id.clone(), entry);
        }
        Ok(state)
    }
}

/// One instance in a desired firewall state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredInstance {
    /// The instance the rules apply to.
    pub target: InstanceTargetSpec,
    /// Disable filtering for this instance.
    #[serde(default)]
    pub bypass: bool,
    /// The ordered rules for this instance.
    #[serde(default)]
    pub rules: Vec<DesiredRule>,
    /// The active dynamic mappings for this instance.
    #[serde(default)]
    pub mappings: Vec<DesiredMapping>,
}

/// The wire form of an [`InstanceFirewallTarget`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceTargetSpec {
    /// The provider's instance identifier.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The assigned public IPv4 address, when any.
    #[serde(default)]
    pub public_ip: Option<Ipv4Addr>,
    /// The assigned individual public IPv6 address, when any.
    #[serde(default)]
    pub public_ipv6: Option<Ipv6Addr>,
    /// The delegated public IPv6 router prefix, when any.
    #[serde(default)]
    pub public_ipv6_prefix: Option<Ipv6Prefix>,
}

impl InstanceTargetSpec {
    /// Validate the provider id and convert to the agent-core target.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] naming `provider_id` when it is
    /// blank, too long, or carries control characters.
    pub fn to_target(&self) -> Result<InstanceFirewallTarget, ExecutorError> {
        validate_provider_id(&self.provider_id)?;
        Ok(InstanceFirewallTarget {
            provider_id: self.provider_id.clone(),
            kind: self.kind,
            public_ip: self.public_ip,
            public_ipv6: self.public_ipv6,
            public_ipv6_prefix: self.public_ipv6_prefix,
        })
    }
}

/// One rule in a desired firewall state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredRule {
    /// `allow` or `deny`.
    pub action: String,
    /// `tcp`, `udp`, `icmp`, or `any`.
    pub protocol: String,
    /// Source address or CIDR.
    pub source: String,
    /// Destination address or CIDR.
    pub destination: String,
    /// Port or port range (`22`, `8000-8100`, `any`).
    pub ports: String,
}

impl DesiredRule {
    /// Convert to the agent-core rule shape.
    #[must_use]
    pub fn to_spec(&self) -> FirewallRuleSpec {
        FirewallRuleSpec {
            action: self.action.clone(),
            protocol: self.protocol.clone(),
            source: self.source.clone(),
            destination: self.destination.clone(),
            ports: self.ports.clone(),
        }
    }
}

/// One dynamic mapping in a desired firewall state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredMapping {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Requested lifetime in seconds.
    pub ttl_seconds: u32,
    /// Human-readable description.
    pub description: String,
}

impl DesiredMapping {
    /// Convert to the agent-core request shape.
    #[must_use]
    pub fn to_request(&self) -> DynamicMappingRequest {
        DynamicMappingRequest {
            protocol: self.protocol.clone(),
            public_port: self.public_port,
            private_port: self.private_port,
            ttl_seconds: self.ttl_seconds,
            description: self.description.clone(),
        }
    }

    /// Validate the mapping and compute its expiry.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] naming the invalid field.
    pub fn validate(&self, now_unix_ms: u64) -> Result<DynamicMapping, ExecutorError> {
        reject_script_characters("protocol", &self.protocol)?;
        reject_control_characters("description", &self.description)?;
        validate_mapping(&self.to_request(), now_unix_ms).map_err(ExecutorError::from_domain)
    }
}

/// An instance apply request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyInstanceRequest {
    /// The instance to configure.
    pub target: InstanceTargetSpec,
    /// The ordered rules for the instance.
    #[serde(default)]
    pub rules: Vec<DesiredRule>,
}

/// A dynamic mapping add request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddMappingRequest {
    /// The instance that owns the mapping.
    pub provider_id: String,
    /// The requested mapping.
    pub mapping: DesiredMapping,
}

/// A dynamic mapping removal request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveMappingRequest {
    /// The instance that owns the mapping.
    pub provider_id: String,
    /// `tcp` or `udp`.
    pub protocol: String,
    /// The public port to remove.
    pub public_port: u16,
}

/// An instance lookup by private address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindInstanceRequest {
    /// The instance's private address on its host-side interface.
    pub private_ip: Ipv4Addr,
}

/// An explicit raw-script request, kept only so it can be refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawScriptRequest {
    /// Raw nft script text; never executed.
    pub script: String,
}

/// Validate the ordered rules of one instance.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming the invalid field.
pub(crate) fn validate_rules(rules: &[FirewallRuleSpec]) -> Result<(), ExecutorError> {
    if rules.len() > MAX_RULES_PER_INSTANCE {
        return Err(ExecutorError::Validation {
            field: "rules".to_owned(),
            reason: format!("more than {MAX_RULES_PER_INSTANCE} rules"),
        });
    }
    for rule in rules {
        reject_script_characters("action", &rule.action)?;
        reject_script_characters("protocol", &rule.protocol)?;
        reject_script_characters("source", &rule.source)?;
        reject_script_characters("destination", &rule.destination)?;
        reject_script_characters("ports", &rule.ports)?;
        ValidatedRule::parse(rule).map_err(ExecutorError::from_domain)?;
    }
    Ok(())
}

/// Validate a provider identifier at the executor boundary.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `provider_id`.
pub(crate) fn validate_provider_id(provider_id: &str) -> Result<(), ExecutorError> {
    if provider_id.trim().is_empty() {
        return Err(ExecutorError::Validation {
            field: "provider_id".to_owned(),
            reason: "must not be blank".to_owned(),
        });
    }
    if provider_id.len() > MAX_PROVIDER_ID_BYTES {
        return Err(ExecutorError::Validation {
            field: "provider_id".to_owned(),
            reason: format!("longer than {MAX_PROVIDER_ID_BYTES} bytes"),
        });
    }
    reject_control_characters("provider_id", provider_id)
}

/// Reject characters that could break out of an nftables value.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `field`.
pub(crate) fn reject_script_characters(field: &str, value: &str) -> Result<(), ExecutorError> {
    let forbidden = value.chars().any(|character| {
        character.is_control()
            || matches!(character, ';' | '{' | '}' | '`' | '$' | '\\' | '"' | '\'')
    });
    if forbidden {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "contains characters that are not allowed in a firewall value".to_owned(),
        });
    }
    Ok(())
}

/// Reject control characters in free-form text fields.
///
/// # Errors
///
/// Returns [`ExecutorError::Validation`] naming `field`.
pub(crate) fn reject_control_characters(field: &str, value: &str) -> Result<(), ExecutorError> {
    if value.chars().any(char::is_control) {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "contains control characters".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uplink_validation_names_the_field() {
        let error = validate_uplink("eth0; flush ruleset").expect_err("invalid uplink");
        assert!(matches!(
            error,
            leaf_kernel::error::DomainError::Validation {
                field: "uplink",
                ..
            }
        ));
    }
}
