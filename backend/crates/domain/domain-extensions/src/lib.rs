//! Extension points and hub contracts shared by the extension host, application
//! services, and HTTP catalogs.

pub mod hub;
pub mod points;
pub mod registry;

pub use hub::{ExtensionHubClient, HubCredentials, HubExtension, HubQuery};
pub use points::{
    AdminScreen, BackgroundTaskDefinition, ExtensionCategory, ExtensionPermission,
    ExtensionPointKind, ExtensionPoints, LanguagePack, LanguagePackDecl, PermissionScope,
    RenderHookContribution, RenderHookPosition, ResolvedExtensionPoints, TaskTypeDefinition,
    WebhookTypeDefinition, merge_language_catalog,
};
pub use registry::ExtensionPointRegistry;
