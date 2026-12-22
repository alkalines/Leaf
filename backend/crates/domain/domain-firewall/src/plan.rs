//! Firewall plans, rules, and the server firewall state.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Declares a newtype identifier over a UUID v7.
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
    /// Identifier of a firewall plan.
    FirewallPlanId,
}

/// Whether a rule allows or denies matching traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    /// Allow the traffic.
    Allow,
    /// Deny the traffic.
    Deny,
}

impl RuleAction {
    /// Every action, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Allow, Self::Deny]
    }

    /// The wire form of the action.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }
}

/// The transport protocol a rule matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
    /// ICMP.
    Icmp,
    /// Any protocol.
    Any,
}

impl Protocol {
    /// Every protocol, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [Self::Tcp, Self::Udp, Self::Icmp, Self::Any]
    }

    /// The wire form of the protocol.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
            Self::Icmp => "icmp",
            Self::Any => "any",
        }
    }
}

/// An inclusive port range, or all ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PortRange {
    /// Every port.
    Any,
    /// A single port.
    Single(u16),
    /// An inclusive range.
    Range {
        /// Lowest port.
        from: u16,
        /// Highest port.
        to: u16,
    },
}

impl PortRange {
    /// Build a range, rejecting zero and inverted bounds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a port is zero or `from > to`.
    pub fn between(from: u16, to: u16) -> Result<Self, DomainError> {
        if from == 0 || to == 0 {
            return Err(DomainError::validation("port_range", "port 0 is invalid"));
        }
        if from > to {
            return Err(DomainError::validation("port_range", "inverted range"));
        }

        Ok(Self::Range { from, to })
    }

    /// Build a single-port range.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero.
    pub fn single(port: u16) -> Result<Self, DomainError> {
        if port == 0 {
            return Err(DomainError::validation("port_range", "port 0 is invalid"));
        }

        Ok(Self::Single(port))
    }

    /// Whether the range matches a port.
    #[must_use]
    pub fn matches(&self, port: u16) -> bool {
        match self {
            Self::Any => true,
            Self::Single(only) => *only == port,
            Self::Range { from, to } => port >= *from && port <= *to,
        }
    }
}

/// One rule in a firewall plan or a server firewall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallRule {
    action: RuleAction,
    protocol: Protocol,
    source: String,
    destination: String,
    ports: PortRange,
}

impl FirewallRule {
    /// Build a rule, rejecting blank source or destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the source or destination is
    /// blank.
    pub fn new(
        action: RuleAction,
        protocol: Protocol,
        source: String,
        destination: String,
        ports: PortRange,
    ) -> Result<Self, DomainError> {
        if source.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }
        if destination.trim().is_empty() {
            return Err(DomainError::validation("destination", "blank"));
        }

        Ok(Self {
            action,
            protocol,
            source,
            destination,
            ports,
        })
    }

    /// Whether the rule allows or denies.
    #[must_use]
    pub fn action(&self) -> RuleAction {
        self.action
    }

    /// The protocol matched.
    #[must_use]
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// The source address or CIDR.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The destination address or CIDR.
    #[must_use]
    pub fn destination(&self) -> &str {
        &self.destination
    }

    /// The port range matched.
    #[must_use]
    pub fn ports(&self) -> PortRange {
        self.ports
    }
}

/// Which scope a plan may be applied in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanScope {
    /// An administrator plan, applicable only by an administrator.
    Admin,
    /// An end-user plan, applicable by the server owner.
    EndUser,
}

impl PlanScope {
    /// Every scope, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Admin, Self::EndUser]
    }

    /// The wire form of the scope.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::EndUser => "end_user",
        }
    }
}

/// A named, ordered set of firewall rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallPlan {
    id: FirewallPlanId,
    name: String,
    scope: PlanScope,
    owner: Option<UserId>,
    rules: Vec<FirewallRule>,
}

impl FirewallPlan {
    /// Create an empty plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: FirewallPlanId,
        name: String,
        scope: PlanScope,
        owner: Option<UserId>,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            scope,
            owner,
            rules: Vec::new(),
        })
    }

    /// The plan identifier.
    #[must_use]
    pub fn id(&self) -> FirewallPlanId {
        self.id
    }

    /// The plan name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The scope the plan belongs to.
    #[must_use]
    pub fn scope(&self) -> PlanScope {
        self.scope
    }

    /// The owner of an end-user plan, or `None` for an administrator plan.
    #[must_use]
    pub fn owner(&self) -> Option<UserId> {
        self.owner
    }

    /// The ordered rules.
    #[must_use]
    pub fn rules(&self) -> &[FirewallRule] {
        &self.rules
    }

    /// Append a rule to the end of the plan.
    pub fn add_rule(&mut self, rule: FirewallRule) {
        self.rules.push(rule);
    }

    /// Replace the ordered rule list.
    pub fn set_rules(&mut self, rules: Vec<FirewallRule>) {
        self.rules = rules;
    }

    /// Rename the plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }

    /// Refuse deleting a plan assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when assigned.
    pub fn ensure_deletable(&self, in_use: bool) -> Result<(), DomainError> {
        if in_use {
            return Err(DomainError::conflict(
                "the firewall plan is assigned to a server",
            ));
        }

        Ok(())
    }

    /// Refuse applying the plan when the actor is not allowed to.
    ///
    /// An end-user plan may be applied by its owner or an administrator; an
    /// administrator plan may be applied only by an administrator.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the actor may not apply it.
    pub fn authorize_apply(&self, actor: UserId, actor_is_admin: bool) -> Result<(), DomainError> {
        if actor_is_admin {
            return Ok(());
        }
        match self.scope {
            PlanScope::Admin => Err(DomainError::Forbidden),
            PlanScope::EndUser => match self.owner {
                Some(owner) if owner == actor => Ok(()),
                Some(_) => Err(DomainError::Forbidden),
                None => Ok(()),
            },
        }
    }
}

/// The firewall state of one server: the applied plan and effective rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFirewall {
    server_id: ServerId,
    node_id: NodeId,
    plan_id: Option<FirewallPlanId>,
    rules: Vec<FirewallRule>,
    #[serde(default)]
    refusal: Option<String>,
}

impl ServerFirewall {
    /// Create an empty firewall for a server.
    #[must_use]
    pub fn new(server_id: ServerId, node_id: NodeId) -> Self {
        Self {
            server_id,
            node_id,
            plan_id: None,
            rules: Vec::new(),
            refusal: None,
        }
    }

    /// The server.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node the server runs on.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The applied plan, when any.
    #[must_use]
    pub fn plan_id(&self) -> Option<FirewallPlanId> {
        self.plan_id
    }

    /// The effective rules.
    #[must_use]
    pub fn rules(&self) -> &[FirewallRule] {
        &self.rules
    }

    /// The node's last refusal of a rule set, when it rejected one.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// Record the node's refusal of a rule set.
    pub fn record_refusal(&mut self, reason: String) {
        self.refusal = Some(reason);
    }

    /// Clear the recorded refusal.
    pub fn clear_refusal(&mut self) {
        self.refusal = None;
    }

    /// Apply a plan's rules, authorizing the actor first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the actor may not apply the plan.
    pub fn apply_plan(
        &mut self,
        plan: &FirewallPlan,
        actor: UserId,
        actor_is_admin: bool,
    ) -> Result<(), DomainError> {
        plan.authorize_apply(actor, actor_is_admin)?;
        self.plan_id = Some(plan.id());
        self.rules = plan.rules().to_vec();
        Ok(())
    }

    /// Remove the applied plan and clear the rules.
    pub fn clear(&mut self) {
        self.plan_id = None;
        self.rules.clear();
        self.refusal = None;
    }

    /// Replace the rules directly with administrator-managed rules.
    pub fn set_rules(&mut self, rules: Vec<FirewallRule>) {
        self.rules = rules;
    }
}

/// The kind of firewall a node runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeFirewallKind {
    /// `ConfigServer Security & Firewall`.
    Csf,
    /// The node's native firewall.
    Native,
    /// The node reports no supported firewall.
    Unsupported,
}

impl NodeFirewallKind {
    /// Whether the node exposes firewall controls.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

/// A node's firewall status and rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeFirewall {
    node_id: NodeId,
    kind: NodeFirewallKind,
    enabled: bool,
    rules: Vec<FirewallRule>,
}

impl NodeFirewall {
    /// Record a node's firewall status.
    #[must_use]
    pub fn new(node_id: NodeId, kind: NodeFirewallKind, enabled: bool) -> Self {
        Self {
            node_id,
            kind,
            enabled,
            rules: Vec::new(),
        }
    }

    /// The node.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The firewall kind the node runs.
    #[must_use]
    pub fn kind(&self) -> NodeFirewallKind {
        self.kind
    }

    /// Whether the firewall is enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The node's current rules.
    #[must_use]
    pub fn rules(&self) -> &[FirewallRule] {
        &self.rules
    }

    /// Replace the node's rules.
    pub fn set_rules(&mut self, rules: Vec<FirewallRule>) {
        self.rules = rules;
    }

    /// Enable or disable the firewall, refusing an unsupported node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node has no firewall.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), DomainError> {
        if !self.kind.is_supported() {
            return Err(DomainError::unavailable("node firewall"));
        }
        self.enabled = enabled;
        Ok(())
    }
}

/// One server's outcome in a bulk firewall application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BulkApplyOutcome {
    /// The rules were applied to the server.
    Applied(ServerId),
    /// The server refused the application with a reason.
    Failed {
        /// The server.
        server_id: ServerId,
        /// Why it failed.
        reason: String,
    },
}

/// The outcome of applying rules to several servers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BulkApplyReport {
    /// The servers that received the rules.
    pub applied: Vec<ServerId>,
    /// The servers that refused, with reasons.
    pub failures: Vec<(ServerId, String)>,
}

impl BulkApplyReport {
    /// Record the outcome of one server.
    pub fn record(&mut self, outcome: BulkApplyOutcome) {
        match outcome {
            BulkApplyOutcome::Applied(server_id) => self.applied.push(server_id),
            BulkApplyOutcome::Failed { server_id, reason } => {
                self.failures.push((server_id, reason));
            }
        }
    }

    /// Whether every server succeeded.
    #[must_use]
    pub fn all_succeeded(&self) -> bool {
        self.failures.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow_ssh() -> FirewallRule {
        FirewallRule::new(
            RuleAction::Allow,
            Protocol::Tcp,
            "0.0.0.0/0".to_owned(),
            "0.0.0.0/0".to_owned(),
            PortRange::single(22).expect("valid port"),
        )
        .expect("valid rule")
    }

    #[test]
    fn plan_holds_ordered_rules() {
        let mut plan = FirewallPlan::new(
            FirewallPlanId::new(),
            "ssh".to_owned(),
            PlanScope::Admin,
            None,
        )
        .expect("valid plan");
        plan.add_rule(allow_ssh());

        assert_eq!(plan.rules().len(), 1);
        assert_eq!(plan.rules()[0].action(), RuleAction::Allow);
        assert_eq!(plan.rules()[0].ports(), PortRange::Single(22));
    }

    #[test]
    fn plan_in_use_cannot_be_deleted() {
        let plan = FirewallPlan::new(
            FirewallPlanId::new(),
            "ssh".to_owned(),
            PlanScope::Admin,
            None,
        )
        .expect("valid plan");

        let error = plan
            .ensure_deletable(true)
            .expect_err("assigned to a server");
        assert!(matches!(error, DomainError::Conflict(_)));
        plan.ensure_deletable(false).expect("unused");
    }

    #[test]
    fn user_cannot_apply_an_admin_plan() {
        let plan = FirewallPlan::new(
            FirewallPlanId::new(),
            "locked".to_owned(),
            PlanScope::Admin,
            None,
        )
        .expect("valid plan");
        let user = UserId::new();

        let error = plan
            .authorize_apply(user, false)
            .expect_err("admin plan refused to a user");
        assert_eq!(error, DomainError::Forbidden);
        plan.authorize_apply(UserId::new(), true)
            .expect("admin applies admin plan");
    }

    #[test]
    fn end_user_plan_is_applicable_by_its_owner() {
        let owner = UserId::new();
        let plan = FirewallPlan::new(
            FirewallPlanId::new(),
            "mine".to_owned(),
            PlanScope::EndUser,
            Some(owner),
        )
        .expect("valid plan");

        plan.authorize_apply(owner, false).expect("owner applies");
        assert_eq!(
            plan.authorize_apply(UserId::new(), false),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn applying_and_clearing_updates_the_server_firewall() {
        let mut plan = FirewallPlan::new(
            FirewallPlanId::new(),
            "ssh".to_owned(),
            PlanScope::Admin,
            None,
        )
        .expect("valid plan");
        plan.add_rule(allow_ssh());
        let mut firewall = ServerFirewall::new(ServerId::new(), NodeId::new());

        firewall
            .apply_plan(&plan, UserId::new(), true)
            .expect("admin applies");
        assert_eq!(firewall.plan_id(), Some(plan.id()));
        assert_eq!(firewall.rules().len(), 1);

        firewall.clear();
        assert_eq!(firewall.plan_id(), None);
        assert_eq!(firewall.rules(), Vec::new());
    }

    #[test]
    fn port_range_validates_bounds() {
        assert!(PortRange::single(0).is_err());
        assert!(PortRange::between(0, 10).is_err());
        assert!(PortRange::between(80, 22).is_err());
        let range = PortRange::between(80, 443).expect("valid range");
        assert!(range.matches(80));
        assert!(range.matches(443));
        assert!(!range.matches(444));
        assert!(PortRange::Any.matches(1));
    }

    #[test]
    fn blank_source_or_destination_is_rejected() {
        assert!(
            FirewallRule::new(
                RuleAction::Deny,
                Protocol::Any,
                " ".to_owned(),
                "0.0.0.0/0".to_owned(),
                PortRange::Any,
            )
            .is_err()
        );
    }

    #[test]
    fn unsupported_node_reports_the_firewall_unavailable() {
        let mut node = NodeFirewall::new(NodeId::new(), NodeFirewallKind::Unsupported, false);
        let error = node.set_enabled(true).expect_err("no firewall");
        assert!(matches!(error, DomainError::Unavailable(_)));
        assert!(!node.kind().is_supported());

        let mut csf = NodeFirewall::new(NodeId::new(), NodeFirewallKind::Csf, true);
        csf.set_enabled(false).expect("csf supports toggling");
        assert!(!csf.is_enabled());
    }

    #[test]
    fn bulk_report_separates_successes_and_failures() {
        let mut report = BulkApplyReport::default();
        report.record(BulkApplyOutcome::Applied(ServerId::new()));
        report.record(BulkApplyOutcome::Failed {
            server_id: ServerId::new(),
            reason: "node unreachable".to_owned(),
        });

        assert_eq!(report.applied.len(), 1);
        assert_eq!(report.failures.len(), 1);
        assert!(!report.all_succeeded());
    }
}
