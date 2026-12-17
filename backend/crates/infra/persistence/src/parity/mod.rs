//! `Pg` repositories for the parity ports.
//!
//! Each parity table stores its aggregate as jsonb beside the lookup columns
//! the domain queries by. The adapters map explicitly in both directions.

pub mod media;
pub mod networking;
pub mod other;
pub mod storage;

pub use media::{
    PgDistributionRepository, PgIsoRepository, PgMediaGroupRepository, PgTemplateRepository,
};
pub use networking::{
    PgDnsServerRepository, PgDnsZoneRepository, PgDomainForwardingRepository, PgIpPoolRepository,
    PgIpv6SubnetRepository, PgNetworkOperationsRepository, PgSecurityGroupRepository,
    PgVpcRepository,
};
pub use other::{
    PgAclRepository, PgApiCredentialRepository, PgAuditLogRepository, PgBackupPlanRepository,
    PgBackupRepository, PgBackupServerRepository, PgBaremetalRepository,
    PgConsoleSessionRepository, PgDatacenterRepository, PgDnsPlanRepository,
    PgEmailTemplateRepository, PgFirewallPlanRepository, PgHighAvailabilityRepository,
    PgHookRepository, PgImportSourceRepository, PgLoadBalancerRepository, PgMonitoringRepository,
    PgNodeGroupRepository, PgNoticeRepository, PgPanelSettingsRepository,
    PgPassthroughDeviceRepository, PgRecipeRepository, PgServerFirewallRepository,
    PgServerGroupRepository, PgTaskRepository, PgUserPlanRepository, PgVpsPlanRepository,
};
pub use storage::{
    PgDiskRepository, PgPoolRepository, PgStorageServerRepository, PgVolumeRepository,
};
