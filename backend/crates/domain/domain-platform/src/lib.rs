//! Platform: node groups, HA, imports, baremetal, load balancers, passthrough,
//! plans, ACLs, API credentials, notices, email, branding, recipes, hooks, and
//! panel settings.

pub mod access;
pub mod host_ports;
pub mod ids;
pub mod infrastructure;
pub mod mcp;
pub mod panel;
pub mod plans;
pub mod ports;
pub mod tools;
pub mod tools_ports;
pub mod workloads;

pub use access::{AclResource, AdminAcl, ApiCredential, CredentialScope};
pub use host_ports::{
    CertificateIssuer, DatabaseMaintenance, HostInfo, IssuedCertificate, PanelHost, ServiceState,
    UpdateManifest, UpdateSource,
};
pub use ids::{
    AclId, ApiCredentialId, BaremetalId, DatacenterId, DnsPlanId, EmailTemplateId, FloorId,
    ImportSourceId, LoadBalancerId, NodeGroupId, NoticeId, PassthroughDeviceId, RackId,
    RackPositionId, RecipeId, ServerGroupId, UserPlanId, VpsPlanId,
};
pub use infrastructure::{
    BaremetalServer, Datacenter, DeviceKind, DiscoveredInstance, FailoverEvent, Floor,
    HighAvailability, ImportPlatform, ImportProvenance, ImportSource, LoadBalancer,
    LoadBalancerAlgorithm, LoadBalancerCertificate, LoadBalancerMember, LoadBalancerMode,
    LoadBalancerStats, ManagementController, NodeGroup, PassthroughDevice, Rack, RackPosition,
    ServerGroup,
};
pub use mcp::{McpKey, McpSettings};
pub use panel::{
    Branding, CloudSetup, EmailSettings, EmailTemplate, EmailTemplateKind, HookPoint,
    HookRegistration, HookValues, LicenseInfo, MailTransport, NodeVirtualization, Notice,
    NoticeAudience, PanelOperations, PanelSetting, Recipe, RenderedEmail, SearchHit, SearchQuery,
    SearchableServer, SupportGrant, VirtualizationKind, WriteRefusal, ordered_hooks,
    visible_servers,
};
pub use plans::{
    DnsPlan, PlanFeatures, PlanResources, RequestedResources, UserPlan, UserPlanCaps, UserUsage,
    VpsPlan,
};
pub use ports::{
    AclRepository, ApiCredentialRepository, BaremetalRepository, DatacenterRepository,
    DnsPlanRepository, EmailTemplateRepository, HighAvailabilityRepository, HookRepository,
    ImportSourceRepository, LoadBalancerRepository, NodeGroupRepository, NoticeRepository,
    PanelSettingsRepository, PassthroughDeviceRepository, RecipeRepository, ServerGroupRepository,
    UserPlanRepository, VpsPlanRepository,
};
pub use tools::{
    ComposeProject, ComposeService, Container, ContainerRuntime, ContainerStatus, FileEntry,
    InstalledApplication, Installer, PortMapping, RestartPolicy, SftpCredential, TerminalSession,
    find_installer, installer_catalog,
};
pub use tools_ports::{
    ApplicationStore, ContainerStore, FileStore, SftpCredentialStore, VirtAiStore,
};
pub use workloads::{EffectiveVirtAi, VirtAiOverride, VirtAiSettings};
