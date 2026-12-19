//! Extension points and hub contracts shared by the extension host, application
//! services, and HTTP catalogs.
pub mod execution;
pub mod hub;
pub mod management;
pub mod points;
pub mod registry;
pub mod settings;
pub mod status;

pub use execution::ExtensionExecutor;
pub use hub::{ExtensionHubClient, HubCredentials, HubExtension, HubQuery};
pub use management::{
    ExtensionCompatibility, ExtensionHostPort, ExtensionHubConfig, ExtensionManifestSummary,
    ExtensionSummary,
};
pub use points::{
    AdminScreen, AvatarProviderDefinition, BackgroundTaskDefinition, BackupAdapterDefinition,
    CaptchaProviderDefinition, EggFeatureDefinition, ExtensionCategory, ExtensionPermission,
    ExtensionPointKind, ExtensionPoints, LanguagePack, LanguagePackDecl, OAuthProviderDefinition,
    PermissionScope, RenderHookContribution, RenderHookPosition, ResolvedExtensionPoints,
    TaskTypeDefinition, WebhookTypeDefinition, merge_language_catalog,
};
pub use registry::ExtensionPointRegistry;
pub use settings::{ExtensionSettingField, ExtensionSettingsForm};
pub use status::ExtensionStatus;
