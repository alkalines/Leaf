//! Extension host: manifest discovery, archive import, lifecycle, and
//! sandboxed WASI execution for panel extensions and language packs.

pub mod archive;
pub mod error;
pub mod host;
pub mod hub;
pub mod limits;
pub mod management;
pub mod manifest;
pub mod ports;
pub mod sandbox;
pub mod state;
pub mod status;
pub mod updates;

pub use error::ExtensionError;
pub use host::{ExtensionHost, HostConfig};
pub use hub::{ExtensionHub, HttpExtensionHubClient};
pub use limits::HostLimits;
pub use management::ExtensionHostAdapter;
pub use manifest::{
    Capabilities, ExtensionCategory, ExtensionId, Manifest, SettingField, setting_env_key,
    validate_http_host, validate_http_url, validate_update_source,
};
pub use ports::{
    ExtensionArchiveFetcher, ExtensionHttpClient, ExtensionRegistrationHook, ExtensionUpdate,
    ExtensionUpdateSource, FetchedArchive, HostPorts, NoArchiveFetcher, NoHttpClient,
    NoRegistrationHook, NoUpdateSource, RegistryRegistrationHook,
};
pub use sandbox::ExecutionOutput;
pub use status::{Extension, ExtensionStatus, LoadError, LoadReport, LoadedExtension};
pub use updates::{HttpExtensionArchiveFetcher, HttpExtensionUpdateSource};
