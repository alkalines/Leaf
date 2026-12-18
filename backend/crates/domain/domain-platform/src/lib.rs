//! Platform: node groups, HA, imports, baremetal, load balancers, passthrough,
//! plans, API credentials, notices, email, recipes, hooks, and panel settings.

pub mod access;
pub mod host_ports;
pub mod ids;
pub mod infrastructure;
pub mod panel;
pub mod plans;
pub mod ports;
pub mod tools;
pub mod tools_ports;
pub mod updater;
pub mod workloads;

pub use access::{ApiCredential, CredentialScope};
pub use host_ports::{
    CertificateIssuer, DatabaseMaintenance, HostInfo, IssuedCertificate, PanelHost, ServiceState,
    UpdateManifest, UpdateReadiness, UpdateSource,
};
pub use ids::{
    ApiCredentialId, BaremetalId, DatacenterId, DnsPlanId, EmailTemplateId, FloorId,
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
pub use panel::{
    CloudSetup, EmailSettings, EmailTemplate, EmailTemplateKind, HookPoint, HookRegistration,
    HookValues, LicenseInfo, MailTransport, NodeVirtualization, Notice, NoticeAudience,
    PanelCertificate, PanelOperations, PanelSetting, Recipe, RenderedEmail, SearchHit, SearchQuery,
    SearchableServer, SupportGrant, TemplateMailer, VirtualizationKind, WriteRefusal,
    ordered_hooks, visible_servers,
};
pub use plans::{
    DnsPlan, PlanFeatures, PlanResources, RequestedResources, UserPlan, UserPlanCaps, UserUsage,
    VpsPlan,
};
pub use ports::{
    ApiCredentialRepository, BaremetalRepository, DatacenterRepository, DnsPlanRepository,
    EmailTemplateRepository, HighAvailabilityRepository, HookRepository, ImportSourceRepository,
    LoadBalancerRepository, NodeGroupRepository, NoticeRepository, PanelSettingsRepository,
    PassthroughDeviceRepository, RecipeRepository, ServerGroupRepository, UserPlanRepository,
    VpsPlanRepository,
};
pub use tools::{
    ComposeProject, ComposeService, Container, ContainerRuntime, ContainerStatus, FileEntry,
    InstalledApplication, Installer, PortMapping, RestartPolicy, SftpCredential, TerminalSession,
    find_installer, installer_catalog,
};
pub use tools_ports::{
    ApplicationStore, ContainerStore, FileStore, SftpCredentialStore, VirtAiStore,
};
pub use updater::{
    MINIMUM_UPDATE_FREE_DISK_GB, StepState, UpdateRequest, UpdateState, UpdateStatus, UpdateStep,
    UpdateStepStatus, compare_versions, is_newer, sha256_hex, validate_update_archive,
};
pub use workloads::{EffectiveVirtAi, VirtAiOverride, VirtAiSettings};
