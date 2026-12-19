//! The server configuration document stored in backups and exported by an
//! administrator.

use std::collections::BTreeMap;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::EggId;
use serde::{Deserialize, Serialize, Serializer};

use crate::kind::ServerKind;
use crate::limits::FeatureLimits;
use crate::server::Server;
use crate::spec::ServerSpec;

/// The portable description of a server: its identity, resources, startup,
/// egg, variables, and feature quotas.
///
/// The serialized form is flat so an operator can read or edit the exported
/// JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfiguration {
    name: String,
    kind: ServerKind,
    spec: ServerSpec,
    startup: Option<String>,
    egg_id: Option<EggId>,
    egg_variables: BTreeMap<String, String>,
    feature_limits: FeatureLimits,
}

/// The flat JSON shape written by [`ServerConfiguration::to_json`].
#[derive(Serialize)]
struct ConfigurationOut<'a> {
    name: &'a str,
    kind: ServerKind,
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    image: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    startup: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    egg_id: Option<EggId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    egg_variables: &'a BTreeMap<String, String>,
    feature_limits: FeatureLimits,
}

impl Serialize for ServerConfiguration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ConfigurationOut {
            name: &self.name,
            kind: self.kind,
            cores: self.spec.cores(),
            memory_mb: self.spec.memory_mb(),
            disk_gb: self.spec.disk_gb(),
            image: self.spec.image(),
            startup: &self.startup,
            egg_id: self.egg_id,
            egg_variables: &self.egg_variables,
            feature_limits: self.feature_limits,
        }
        .serialize(serializer)
    }
}

/// The raw shape read from an imported document before validation.
#[derive(Deserialize)]
struct ConfigurationDocument {
    name: String,
    kind: ServerKind,
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    image: String,
    #[serde(default)]
    startup: Option<String>,
    #[serde(default)]
    egg_id: Option<EggId>,
    #[serde(default)]
    egg_variables: BTreeMap<String, String>,
    #[serde(default)]
    feature_limits: FeatureLimits,
}

impl ServerConfiguration {
    /// Build a validated configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, the startup
    /// command is blank, or a startup command is given without an egg.
    pub fn new(
        name: String,
        kind: ServerKind,
        spec: ServerSpec,
        startup: Option<String>,
        egg_id: Option<EggId>,
        egg_variables: BTreeMap<String, String>,
        feature_limits: FeatureLimits,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if startup
            .as_deref()
            .is_some_and(|text| text.trim().is_empty())
        {
            return Err(DomainError::validation("startup", "blank"));
        }
        if startup.is_some() && egg_id.is_none() {
            return Err(DomainError::validation("startup", "requires an egg"));
        }
        Ok(Self {
            name,
            kind,
            spec,
            startup,
            egg_id,
            egg_variables,
            feature_limits,
        })
    }

    /// Capture a server's configuration.
    #[must_use]
    pub fn from_server(server: &Server) -> Self {
        Self {
            name: server.name().to_owned(),
            kind: server.kind(),
            spec: server.spec().clone(),
            startup: server.startup().map(ToOwned::to_owned),
            egg_id: server.egg_id(),
            egg_variables: server.egg_variables().clone(),
            feature_limits: server.feature_limits(),
        }
    }

    /// Parse and validate an imported configuration document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document is malformed or a
    /// resource value is outside the allowed range.
    pub fn parse(value: &serde_json::Value) -> Result<Self, DomainError> {
        let document: ConfigurationDocument = serde_json::from_value(value.clone())
            .map_err(|error| DomainError::validation("configuration", error.to_string()))?;
        let spec = ServerSpec::builder()
            .cores(document.cores)
            .memory_mb(document.memory_mb)
            .disk_gb(document.disk_gb)
            .image(document.image)
            .build()?;
        Self::new(
            document.name,
            document.kind,
            spec,
            document.startup,
            document.egg_id,
            document.egg_variables,
            document.feature_limits,
        )
    }

    /// Render the configuration as a JSON document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document cannot serialize.
    pub fn to_json(&self) -> Result<serde_json::Value, DomainError> {
        serde_json::to_value(self)
            .map_err(|error| DomainError::validation("configuration", error.to_string()))
    }

    /// The server name the configuration carries.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The server kind.
    #[must_use]
    pub fn kind(&self) -> ServerKind {
        self.kind
    }

    /// The resource spec.
    #[must_use]
    pub fn spec(&self) -> &ServerSpec {
        &self.spec
    }

    /// The selected startup command, when any.
    #[must_use]
    pub fn startup(&self) -> Option<&str> {
        self.startup.as_deref()
    }

    /// The egg the server uses, when any.
    #[must_use]
    pub fn egg_id(&self) -> Option<EggId> {
        self.egg_id
    }

    /// The egg variable values.
    #[must_use]
    pub fn egg_variables(&self) -> &BTreeMap<String, String> {
        &self.egg_variables
    }

    /// The feature quotas.
    #[must_use]
    pub fn feature_limits(&self) -> FeatureLimits {
        self.feature_limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::owner::ServerOwner;
    use leaf_kernel::id::{NodeId, ServerId};

    fn spec() -> ServerSpec {
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec")
    }

    #[test]
    fn round_trip_keeps_kind_resources_startup_and_egg() {
        let egg = EggId::new();
        let configuration = ServerConfiguration::new(
            "mine".to_owned(),
            ServerKind::Game,
            spec(),
            Some("java -jar server.jar".to_owned()),
            Some(egg),
            BTreeMap::from([("MEMORY".to_owned(), "1G".to_owned())]),
            FeatureLimits::new(1, 2, 3),
        )
        .expect("valid configuration");

        let document = configuration.to_json().expect("serializes");
        let parsed = ServerConfiguration::parse(&document).expect("parses back");
        assert_eq!(parsed, configuration);
        assert_eq!(parsed.kind(), ServerKind::Game);
        assert_eq!(parsed.spec().cores(), 2);
        assert_eq!(parsed.startup(), Some("java -jar server.jar"));
        assert_eq!(parsed.egg_id(), Some(egg));
        assert_eq!(parsed.feature_limits().backups(), 3);
    }

    #[test]
    fn from_server_captures_the_exported_fields() {
        let mut server = Server::new(
            ServerId::new(),
            ServerOwner::User(leaf_kernel::id::UserId::new()),
            NodeId::new(),
            "web".to_owned(),
            ServerKind::Container,
            spec(),
        )
        .expect("a valid server");
        server.set_startup(Some("start".to_owned()));
        server.set_egg_id(Some(EggId::new()));

        let configuration = ServerConfiguration::from_server(&server);
        assert_eq!(configuration.name(), "web");
        assert_eq!(configuration.kind(), ServerKind::Container);
        assert_eq!(configuration.spec().memory_mb(), 1024);
        assert_eq!(configuration.startup(), Some("start"));
    }

    #[test]
    fn invalid_documents_are_rejected() {
        let valid = ServerConfiguration::new(
            "mine".to_owned(),
            ServerKind::Container,
            spec(),
            None,
            None,
            BTreeMap::new(),
            FeatureLimits::default(),
        )
        .expect("valid")
        .to_json()
        .expect("serializes");

        let mut zero_cores = valid.clone();
        zero_cores["cores"] = serde_json::json!(0);
        assert!(ServerConfiguration::parse(&zero_cores).is_err());

        let mut blank_name = valid.clone();
        blank_name["name"] = serde_json::json!("  ");
        assert!(ServerConfiguration::parse(&blank_name).is_err());

        let mut startup_without_egg = valid;
        startup_without_egg["startup"] = serde_json::json!("start");
        assert!(ServerConfiguration::parse(&startup_without_egg).is_err());
    }
}
