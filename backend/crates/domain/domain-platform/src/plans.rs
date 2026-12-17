//! VPS plans, user plans, and their resource and feature limits.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::ids::{DnsPlanId, UserPlanId, VpsPlanId};

/// The feature switches a VPS plan grants.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch is an independent plan entitlement read from the API"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanFeatures {
    /// ISO images may be attached.
    pub iso: bool,
    /// Rescue mode may be enabled.
    pub rescue: bool,
    /// Self-shutdown may be configured.
    pub self_shutdown: bool,
    /// The OS may be rebuilt.
    pub rebuild: bool,
    /// VPCs may be created.
    pub vpc: bool,
}

/// The resources a VPS plan assigns to a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanResources {
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    bandwidth_gb: u64,
}

impl PlanResources {
    /// Build a resource bundle.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a resource is zero.
    pub fn new(
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        bandwidth_gb: u64,
    ) -> Result<Self, DomainError> {
        if cores == 0 {
            return Err(DomainError::validation("cores", "must be positive"));
        }
        if memory_mb == 0 {
            return Err(DomainError::validation("memory_mb", "must be positive"));
        }
        if disk_gb == 0 {
            return Err(DomainError::validation("disk_gb", "must be positive"));
        }

        Ok(Self {
            cores,
            memory_mb,
            disk_gb,
            bandwidth_gb,
        })
    }

    /// Virtual CPU cores.
    #[must_use]
    pub fn cores(&self) -> u32 {
        self.cores
    }

    /// Memory in megabytes.
    #[must_use]
    pub fn memory_mb(&self) -> u64 {
        self.memory_mb
    }

    /// Disk in gigabytes.
    #[must_use]
    pub fn disk_gb(&self) -> u64 {
        self.disk_gb
    }

    /// Monthly bandwidth in gigabytes; zero means unlimited.
    #[must_use]
    pub fn bandwidth_gb(&self) -> u64 {
        self.bandwidth_gb
    }
}

/// A reusable VPS plan servers are created from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpsPlan {
    id: VpsPlanId,
    name: String,
    resources: PlanResources,
    features: PlanFeatures,
    reinstall_limit: u32,
    price_cents: Option<u64>,
    enabled: bool,
    user_plan_ids: BTreeSet<UserPlanId>,
}

impl VpsPlan {
    /// Create an enabled plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: VpsPlanId,
        name: String,
        resources: PlanResources,
        features: PlanFeatures,
        reinstall_limit: u32,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            resources,
            features,
            reinstall_limit,
            price_cents: None,
            enabled: true,
            user_plan_ids: BTreeSet::new(),
        })
    }

    /// The plan identifier.
    #[must_use]
    pub fn id(&self) -> VpsPlanId {
        self.id
    }

    /// The plan name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The resources assigned.
    #[must_use]
    pub fn resources(&self) -> PlanResources {
        self.resources
    }

    /// The feature switches granted.
    #[must_use]
    pub fn features(&self) -> PlanFeatures {
        self.features
    }

    /// The OS reinstall limit; zero means unlimited.
    #[must_use]
    pub fn reinstall_limit(&self) -> u32 {
        self.reinstall_limit
    }

    /// The price in cents, when set.
    #[must_use]
    pub fn price_cents(&self) -> Option<u64> {
        self.price_cents
    }

    /// Whether the plan can be selected at creation.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The user plans allowed to select this plan.
    #[must_use]
    pub fn user_plan_ids(&self) -> &BTreeSet<UserPlanId> {
        &self.user_plan_ids
    }

    /// Set the pricing metadata.
    pub fn set_price_cents(&mut self, price_cents: Option<u64>) {
        self.price_cents = price_cents;
    }

    /// Enable or disable the plan.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Allow a user plan to select this plan.
    pub fn allow_for_user_plan(&mut self, user_plan: UserPlanId) {
        self.user_plan_ids.insert(user_plan);
    }

    /// Whether a user on `user_plan` may select the plan.
    #[must_use]
    pub fn is_visible_to(&self, user_plan: Option<UserPlanId>, is_admin: bool) -> bool {
        if is_admin {
            return true;
        }
        if !self.enabled {
            return false;
        }
        match user_plan {
            None => true,
            Some(plan) => self.user_plan_ids.is_empty() || self.user_plan_ids.contains(&plan),
        }
    }

    /// Refuse deleting the plan while servers reference it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when in use.
    pub fn ensure_deletable(&self, referenced_by_servers: bool) -> Result<(), DomainError> {
        if referenced_by_servers {
            return Err(DomainError::conflict("the plan is referenced by servers"));
        }

        Ok(())
    }

    /// Check whether the plan name collides with another plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when names match.
    pub fn ensure_unique_name(&self, other: &Self) -> Result<(), DomainError> {
        if self.name.eq_ignore_ascii_case(&other.name) {
            return Err(DomainError::conflict(
                "a plan with that name already exists",
            ));
        }

        Ok(())
    }
}

/// The caps a user plan imposes on one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPlanCaps {
    /// Maximum servers; zero means unlimited.
    pub max_servers: u32,
    /// Maximum total memory in megabytes; zero means unlimited.
    pub max_memory_mb: u64,
    /// Maximum total disk in gigabytes; zero means unlimited.
    pub max_disk_gb: u64,
    /// Maximum monthly bandwidth in gigabytes; zero means unlimited.
    pub max_bandwidth_gb: u64,
    /// Maximum backups; zero means unlimited.
    pub max_backups: u32,
    /// Maximum VPCs; zero means unlimited.
    pub max_vpcs: u32,
    /// Whether the user may create servers from plans.
    pub can_use_plans: bool,
}

/// The current usage counted against a user's caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UserUsage {
    /// Servers owned.
    pub servers: u32,
    /// Total memory in megabytes across servers.
    pub memory_mb: u64,
    /// Total disk in gigabytes across servers.
    pub disk_gb: u64,
    /// Monthly bandwidth in gigabytes.
    pub bandwidth_gb: u64,
    /// Backups stored.
    pub backups: u32,
    /// VPCs owned.
    pub vpcs: u32,
}

/// The resources a user wants to add.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RequestedResources {
    /// Memory in megabytes of the new server.
    pub memory_mb: u64,
    /// Disk in gigabytes of the new server.
    pub disk_gb: u64,
    /// Bandwidth in gigabytes of the new server.
    pub bandwidth_gb: u64,
}

/// A plan capping a user's total resource usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPlan {
    id: UserPlanId,
    name: String,
    caps: UserPlanCaps,
    assigned_users: BTreeSet<UserId>,
}

impl UserPlan {
    /// Create a user plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(id: UserPlanId, name: String, caps: UserPlanCaps) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            caps,
            assigned_users: BTreeSet::new(),
        })
    }

    /// The plan identifier.
    #[must_use]
    pub fn id(&self) -> UserPlanId {
        self.id
    }

    /// The plan name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The caps.
    #[must_use]
    pub fn caps(&self) -> UserPlanCaps {
        self.caps
    }

    /// Replace the caps.
    pub fn set_caps(&mut self, caps: UserPlanCaps) {
        self.caps = caps;
    }

    /// Assign the plan to a user.
    pub fn assign(&mut self, user: UserId) {
        self.assigned_users.insert(user);
    }

    /// Remove the plan from a user.
    pub fn unassign(&mut self, user: UserId) -> bool {
        self.assigned_users.remove(&user)
    }

    /// Whether the plan is assigned to a user.
    #[must_use]
    pub fn is_assigned_to(&self, user: UserId) -> bool {
        self.assigned_users.contains(&user)
    }

    /// Refuse adding one more server when the server cap is reached.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the cap is reached.
    pub fn check_server_cap(&self, usage: UserUsage) -> Result<(), DomainError> {
        if self.caps.max_servers > 0 && usage.servers >= self.caps.max_servers {
            return Err(DomainError::conflict("the user plan server cap is reached"));
        }

        Ok(())
    }

    /// Refuse adding a server whose memory would exceed the cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the cap would be exceeded.
    pub fn check_memory_cap(
        &self,
        usage: UserUsage,
        requested: RequestedResources,
    ) -> Result<(), DomainError> {
        if self.caps.max_memory_mb > 0
            && usage.memory_mb.saturating_add(requested.memory_mb) > self.caps.max_memory_mb
        {
            return Err(DomainError::conflict(
                "the user plan memory cap would be exceeded",
            ));
        }

        Ok(())
    }

    /// Check every resource cap for a new server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when any cap would be exceeded.
    pub fn check_new_server(
        &self,
        usage: UserUsage,
        requested: RequestedResources,
    ) -> Result<(), DomainError> {
        self.check_server_cap(usage)?;
        self.check_memory_cap(usage, requested)?;

        if self.caps.max_disk_gb > 0
            && usage.disk_gb.saturating_add(requested.disk_gb) > self.caps.max_disk_gb
        {
            return Err(DomainError::conflict(
                "the user plan disk cap would be exceeded",
            ));
        }
        if self.caps.max_bandwidth_gb > 0
            && usage.bandwidth_gb.saturating_add(requested.bandwidth_gb)
                > self.caps.max_bandwidth_gb
        {
            return Err(DomainError::conflict(
                "the user plan bandwidth cap would be exceeded",
            ));
        }

        Ok(())
    }

    /// Refuse deleting the plan while users are assigned to it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when assigned.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if !self.assigned_users.is_empty() {
            return Err(DomainError::conflict(
                "the user plan is assigned to an account",
            ));
        }

        Ok(())
    }
}

/// A DNS plan limiting zones and records per user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsPlan {
    id: DnsPlanId,
    name: String,
    max_zones: u32,
    max_records: u32,
    #[serde(default)]
    max_records_per_domain: u32,
    #[serde(default = "default_dns_ttl")]
    default_ttl: u32,
    #[serde(default)]
    server_id: Option<uuid::Uuid>,
}

fn default_dns_ttl() -> u32 {
    300
}

impl DnsPlan {
    /// Create a DNS plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: DnsPlanId,
        name: String,
        max_zones: u32,
        max_records: u32,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            max_zones,
            max_records,
            max_records_per_domain: max_records,
            default_ttl: default_dns_ttl(),
            server_id: None,
        })
    }

    /// Create a fully configured DNS plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or server is missing
    /// or the limits or TTL are zero.
    pub fn configure(
        id: DnsPlanId,
        name: String,
        max_zones: u32,
        max_records_per_domain: u32,
        default_ttl: u32,
        server_id: uuid::Uuid,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if max_zones == 0 {
            return Err(DomainError::validation("max_zones", "must be positive"));
        }
        if max_records_per_domain == 0 {
            return Err(DomainError::validation(
                "max_records_per_domain",
                "must be positive",
            ));
        }
        if default_ttl == 0 {
            return Err(DomainError::validation("default_ttl", "must be positive"));
        }

        Ok(Self {
            id,
            name,
            max_zones,
            max_records: max_records_per_domain,
            max_records_per_domain,
            default_ttl,
            server_id: Some(server_id),
        })
    }

    /// The plan identifier.
    #[must_use]
    pub fn id(&self) -> DnsPlanId {
        self.id
    }

    /// The plan name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Maximum zones; zero means unlimited.
    #[must_use]
    pub fn max_zones(&self) -> u32 {
        self.max_zones
    }

    /// Maximum records; zero means unlimited.
    #[must_use]
    pub fn max_records(&self) -> u32 {
        self.max_records
    }

    /// Maximum records in one domain; zero means unlimited.
    #[must_use]
    pub fn max_records_per_domain(&self) -> u32 {
        self.max_records_per_domain
    }

    /// The default TTL for zones on this plan.
    #[must_use]
    pub fn default_ttl(&self) -> u32 {
        self.default_ttl
    }

    /// The `PowerDNS` server that hosts this plan's zones, when set.
    #[must_use]
    pub fn server_id(&self) -> Option<uuid::Uuid> {
        self.server_id
    }

    /// Refuse creating a zone beyond the cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the cap is reached.
    pub fn check_zone_cap(&self, current_zones: u32) -> Result<(), DomainError> {
        if self.max_zones > 0 && current_zones >= self.max_zones {
            return Err(DomainError::conflict("the dns plan zone cap is reached"));
        }

        Ok(())
    }

    /// Refuse creating a record beyond the cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the cap is reached.
    pub fn check_record_cap(&self, current_records: u32) -> Result<(), DomainError> {
        if self.max_records > 0 && current_records >= self.max_records {
            return Err(DomainError::conflict("the dns plan record cap is reached"));
        }

        Ok(())
    }

    /// Refuse creating a record beyond the per-domain cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the cap is reached.
    pub fn check_domain_record_cap(&self, current_records: u32) -> Result<(), DomainError> {
        if self.max_records_per_domain > 0 && current_records >= self.max_records_per_domain {
            return Err(DomainError::conflict(
                "the dns plan per-domain record cap is reached",
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> VpsPlan {
        VpsPlan::new(
            VpsPlanId::new(),
            "starter".to_owned(),
            PlanResources::new(2, 4096, 40, 1000).expect("valid resources"),
            PlanFeatures {
                rebuild: true,
                ..PlanFeatures::default()
            },
            3,
        )
        .expect("valid plan")
    }

    #[test]
    fn plan_carries_resources_features_and_limit() {
        let plan = plan();

        assert_eq!(plan.resources().cores(), 2);
        assert_eq!(plan.resources().memory_mb(), 4096);
        assert!(plan.features().rebuild);
        assert!(!plan.features().iso);
        assert_eq!(plan.reinstall_limit(), 3);
        assert_eq!(plan.resources().bandwidth_gb(), 1000);
    }

    #[test]
    fn plan_in_use_cannot_be_deleted() {
        let plan = plan();
        let error = plan
            .ensure_deletable(true)
            .expect_err("referenced by servers");
        assert!(matches!(error, DomainError::Conflict(_)));
        plan.ensure_deletable(false).expect("unused");
    }

    #[test]
    fn plan_names_are_unique() {
        let first = plan();
        let second = VpsPlan::new(
            VpsPlanId::new(),
            "Starter".to_owned(),
            PlanResources::new(1, 1024, 10, 0).expect("valid"),
            PlanFeatures::default(),
            0,
        )
        .expect("valid plan");

        let error = first.ensure_unique_name(&second).expect_err("duplicate");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn user_sees_only_plans_allowed_for_their_plan() {
        let mut plan = plan();
        let user_plan = UserPlanId::new();
        let other = UserPlanId::new();

        assert!(plan.is_visible_to(Some(other), false));
        plan.allow_for_user_plan(user_plan);
        assert!(plan.is_visible_to(Some(user_plan), false));
        assert!(!plan.is_visible_to(Some(other), false));
        assert!(plan.is_visible_to(Some(other), true));

        plan.set_enabled(false);
        assert!(!plan.is_visible_to(Some(user_plan), false));
    }

    #[test]
    fn user_plan_server_cap_refuses_creation() {
        let plan = UserPlan::new(
            UserPlanId::new(),
            "basic".to_owned(),
            UserPlanCaps {
                max_servers: 2,
                ..UserPlanCaps::default()
            },
        )
        .expect("valid plan");

        let usage = UserUsage {
            servers: 1,
            ..UserUsage::default()
        };
        plan.check_server_cap(usage).expect("below cap");

        let at_cap = UserUsage {
            servers: 2,
            ..UserUsage::default()
        };
        let error = plan.check_server_cap(at_cap).expect_err("at cap");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn user_plan_memory_cap_refuses_exceeding_creation() {
        let plan = UserPlan::new(
            UserPlanId::new(),
            "basic".to_owned(),
            UserPlanCaps {
                max_memory_mb: 8192,
                ..UserPlanCaps::default()
            },
        )
        .expect("valid plan");

        let usage = UserUsage {
            memory_mb: 6144,
            ..UserUsage::default()
        };
        plan.check_memory_cap(
            usage,
            RequestedResources {
                memory_mb: 2048,
                ..RequestedResources::default()
            },
        )
        .expect("fits exactly");

        let error = plan
            .check_memory_cap(
                usage,
                RequestedResources {
                    memory_mb: 4096,
                    ..RequestedResources::default()
                },
            )
            .expect_err("exceeds cap");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn lowering_a_users_cap_refuses_further_creations() {
        let mut plan = UserPlan::new(
            UserPlanId::new(),
            "basic".to_owned(),
            UserPlanCaps {
                max_servers: 5,
                ..UserPlanCaps::default()
            },
        )
        .expect("valid plan");
        let usage = UserUsage {
            servers: 3,
            ..UserUsage::default()
        };

        plan.check_server_cap(usage).expect("under old cap");
        plan.set_caps(UserPlanCaps {
            max_servers: 3,
            ..UserPlanCaps::default()
        });
        let error = plan.check_server_cap(usage).expect_err("cap lowered");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn assigned_user_plan_cannot_be_deleted() {
        let mut plan = UserPlan::new(
            UserPlanId::new(),
            "basic".to_owned(),
            UserPlanCaps::default(),
        )
        .expect("valid plan");
        let user = UserId::new();
        plan.ensure_deletable().expect("unassigned");
        plan.assign(user);
        assert!(plan.is_assigned_to(user));
        assert!(matches!(
            plan.ensure_deletable(),
            Err(DomainError::Conflict(_))
        ));
        assert!(plan.unassign(user));
    }

    #[test]
    fn dns_plan_zone_and_record_caps() {
        let plan = DnsPlan::new(DnsPlanId::new(), "small".to_owned(), 2, 50).expect("valid");

        plan.check_zone_cap(1).expect("under cap");
        assert!(matches!(
            plan.check_zone_cap(2),
            Err(DomainError::Conflict(_))
        ));
        plan.check_record_cap(49).expect("under cap");
        assert!(matches!(
            plan.check_record_cap(50),
            Err(DomainError::Conflict(_))
        ));
    }

    #[test]
    fn zero_resources_are_rejected() {
        assert!(PlanResources::new(0, 1024, 10, 0).is_err());
        assert!(PlanResources::new(1, 0, 10, 0).is_err());
        assert!(PlanResources::new(1, 1024, 0, 0).is_err());
        assert!(PlanResources::new(1, 1024, 10, 0).is_ok());
    }
}
