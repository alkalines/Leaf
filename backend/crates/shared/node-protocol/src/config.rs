//! Typed payloads for pushing a node configuration revision and returning its
//! structured apply result.
//!
//! The panel sends [`ApplyConfigPayload`] with the desired revision, its
//! canonical digest, and the desired document. The node validates the document
//! locally and answers with [`ApplyConfigResultPayload`], which carries the
//! outcome, the resulting applied revision, per-subsystem statuses, field
//! errors, restart-required fields, and whether new exposure is refused.

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;

/// The wire form of a data root purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataRootPurposeDto {
    /// Game and machine volumes.
    Volumes,
    /// Backups.
    Backups,
    /// Archives.
    Archives,
    /// Temporary working data.
    Temp,
    /// Media files.
    Media,
}

impl DataRootPurposeDto {
    /// The stable `snake_case` name the wire uses.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Volumes => "volumes",
            Self::Backups => "backups",
            Self::Archives => "archives",
            Self::Temp => "temp",
            Self::Media => "media",
        }
    }
}

/// One named, purpose-scoped data root on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRootDto {
    name: String,
    path: String,
    purposes: Vec<DataRootPurposeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reserve_bytes: Option<u64>,
}

impl DataRootDto {
    /// Build a data root payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the name or path is blank or
    /// the purposes list is empty.
    pub fn new(
        name: impl Into<String>,
        path: impl Into<String>,
        purposes: Vec<DataRootPurposeDto>,
        reserve_bytes: Option<u64>,
    ) -> Result<Self, ProtocolError> {
        let name = name.into();
        let path = path.into();
        require_text("name", &name)?;
        require_text("path", &path)?;
        if purposes.is_empty() {
            return Err(ProtocolError::Malformed(
                "`purposes` must not be empty".to_owned(),
            ));
        }
        Ok(Self {
            name,
            path,
            purposes,
            reserve_bytes,
        })
    }

    /// The root name referenced by pools and placement.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The directory backing this root.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The purposes this root serves.
    #[must_use]
    pub fn purposes(&self) -> &[DataRootPurposeDto] {
        &self.purposes
    }

    /// The capacity reserved on this root, when set.
    #[must_use]
    pub fn reserve_bytes(&self) -> Option<u64> {
        self.reserve_bytes
    }
}

/// A storage pool bound to a data root on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolSpecDto {
    name: String,
    data_root: String,
    driver: String,
}

impl PoolSpecDto {
    /// Build a pool binding payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when a field is blank.
    pub fn new(
        name: impl Into<String>,
        data_root: impl Into<String>,
        driver: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        let name = name.into();
        let data_root = data_root.into();
        let driver = driver.into();
        require_text("name", &name)?;
        require_text("data_root", &data_root)?;
        require_text("driver", &driver)?;
        Ok(Self {
            name,
            data_root,
            driver,
        })
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name of the data root the pool is bound to.
    #[must_use]
    pub fn data_root(&self) -> &str {
        &self.data_root
    }

    /// The storage driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }
}

/// A subnet the node allocates instance addresses from, on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkSpecDto {
    name: String,
    cidr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gateway: Option<String>,
}

impl NetworkSpecDto {
    /// Build a network payload.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the name or CIDR is blank, or
    /// the gateway is set to a blank string.
    pub fn new(
        name: impl Into<String>,
        cidr: impl Into<String>,
        gateway: Option<String>,
    ) -> Result<Self, ProtocolError> {
        let name = name.into();
        let cidr = cidr.into();
        require_text("name", &name)?;
        require_text("cidr", &cidr)?;
        if let Some(gateway) = &gateway {
            require_text("gateway", gateway)?;
        }
        Ok(Self {
            name,
            cidr,
            gateway,
        })
    }

    /// The network name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The subnet in CIDR notation.
    #[must_use]
    pub fn cidr(&self) -> &str {
        &self.cidr
    }

    /// The gateway address inside the subnet, when set.
    #[must_use]
    pub fn gateway(&self) -> Option<&str> {
        self.gateway.as_deref()
    }
}

/// Named feature toggles for the node firewall, on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallTogglesDto {
    nat: bool,
    forwarding: bool,
}

impl FirewallTogglesDto {
    /// Build the firewall feature toggles.
    #[must_use]
    pub fn new(nat: bool, forwarding: bool) -> Self {
        Self { nat, forwarding }
    }

    /// Whether source NAT through the uplink is enabled.
    #[must_use]
    pub fn nat(self) -> bool {
        self.nat
    }

    /// Whether forwarding to instances is enabled.
    #[must_use]
    pub fn forwarding(self) -> bool {
        self.forwarding
    }
}

/// Firewall settings taken from the desired document, on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallConfigDto {
    uplink: String,
    enabled: bool,
    toggles: FirewallTogglesDto,
}

impl FirewallConfigDto {
    /// Build firewall settings.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] when the uplink is blank.
    pub fn new(
        uplink: impl Into<String>,
        enabled: bool,
        toggles: FirewallTogglesDto,
    ) -> Result<Self, ProtocolError> {
        let uplink = uplink.into();
        require_text("uplink", &uplink)?;
        Ok(Self {
            uplink,
            enabled,
            toggles,
        })
    }

    /// The egress interface the firewall source-NATs through.
    #[must_use]
    pub fn uplink(&self) -> &str {
        &self.uplink
    }

    /// Whether firewall enforcement is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The firewall feature toggles.
    #[must_use]
    pub fn toggles(&self) -> FirewallTogglesDto {
        self.toggles
    }
}

/// `UPnP` IGD responder settings, on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpnpConfigDto {
    enabled: bool,
    max_ttl_seconds: u32,
}

impl UpnpConfigDto {
    /// Build `UPnP` settings.
    #[must_use]
    pub fn new(enabled: bool, max_ttl_seconds: u32) -> Self {
        Self {
            enabled,
            max_ttl_seconds,
        }
    }

    /// Whether the `UPnP` responder is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The longest dynamic mapping lease the responder grants.
    #[must_use]
    pub fn max_ttl_seconds(&self) -> u32 {
        self.max_ttl_seconds
    }
}

/// Typed feature settings owned by the panel, on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeaturesConfigDto {
    upnp: UpnpConfigDto,
}

impl FeaturesConfigDto {
    /// Build feature settings from their sections.
    #[must_use]
    pub fn new(upnp: UpnpConfigDto) -> Self {
        Self { upnp }
    }

    /// The `UPnP` settings.
    #[must_use]
    pub fn upnp(&self) -> &UpnpConfigDto {
        &self.upnp
    }
}

/// The desired configuration document without revision bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredConfigDto {
    data_roots: Vec<DataRootDto>,
    pools: Vec<PoolSpecDto>,
    networks: Vec<NetworkSpecDto>,
    firewall: FirewallConfigDto,
    features: FeaturesConfigDto,
}

impl DesiredConfigDto {
    /// Build a desired document payload from its sections.
    #[must_use]
    pub fn new(
        data_roots: Vec<DataRootDto>,
        pools: Vec<PoolSpecDto>,
        networks: Vec<NetworkSpecDto>,
        firewall: FirewallConfigDto,
        features: FeaturesConfigDto,
    ) -> Self {
        Self {
            data_roots,
            pools,
            networks,
            firewall,
            features,
        }
    }

    /// The named data roots.
    #[must_use]
    pub fn data_roots(&self) -> &[DataRootDto] {
        &self.data_roots
    }

    /// The storage pools.
    #[must_use]
    pub fn pools(&self) -> &[PoolSpecDto] {
        &self.pools
    }

    /// The network subnets.
    #[must_use]
    pub fn networks(&self) -> &[NetworkSpecDto] {
        &self.networks
    }

    /// The firewall settings.
    #[must_use]
    pub fn firewall(&self) -> &FirewallConfigDto {
        &self.firewall
    }

    /// The feature settings.
    #[must_use]
    pub fn features(&self) -> &FeaturesConfigDto {
        &self.features
    }
}

/// The panel's request to apply a desired configuration revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyConfigPayload {
    revision: u64,
    digest: String,
    document: DesiredConfigDto,
}

impl ApplyConfigPayload {
    /// Build an apply request for `revision`, its canonical `digest`, and the
    /// desired `document`.
    #[must_use]
    pub fn new(revision: u64, digest: impl Into<String>, document: DesiredConfigDto) -> Self {
        Self {
            revision,
            digest: digest.into(),
            document,
        }
    }

    /// The pushed revision number.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The canonical digest the panel computed for the document.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The desired configuration document.
    #[must_use]
    pub fn document(&self) -> &DesiredConfigDto {
        &self.document
    }
}

/// What the node did with a pushed desired revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyConfigOutcomeDto {
    /// The revision applied and was persisted.
    Applied,
    /// The same revision and digest were already applied; nothing changed.
    Unchanged,
    /// Local validation rejected the document.
    Rejected,
    /// A subsystem failed; earlier subsystems were rolled back or degraded.
    Failed,
    /// The node rejected the revision as stale and names its current revision.
    Conflict,
}

impl ApplyConfigOutcomeDto {
    /// The stable `snake_case` name the wire uses.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Unchanged => "unchanged",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::Conflict => "conflict",
        }
    }
}

/// One configuration subsystem, on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubsystemDto {
    /// Named data roots.
    DataRoots,
    /// Storage pools bound to data roots.
    Pools,
    /// Networks and subnets.
    Network,
    /// Firewall filtering.
    Firewall,
    /// Feature toggles.
    Features,
}

impl SubsystemDto {
    /// The stable `snake_case` name the wire uses.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DataRoots => "data_roots",
            Self::Pools => "pools",
            Self::Network => "network",
            Self::Firewall => "firewall",
            Self::Features => "features",
        }
    }
}

/// The apply status of one configuration subsystem, on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubsystemResultStatusDto {
    /// The subsystem applied the revision.
    Applied,
    /// The subsystem failed to apply the revision.
    Failed,
    /// The subsystem could not roll back and is degraded.
    Degraded,
}

/// One subsystem's result in an apply report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubsystemResultDto {
    subsystem: SubsystemDto,
    status: SubsystemResultStatusDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl SubsystemResultDto {
    /// Build one subsystem result.
    #[must_use]
    pub fn new(
        subsystem: SubsystemDto,
        status: SubsystemResultStatusDto,
        reason: Option<String>,
    ) -> Self {
        Self {
            subsystem,
            status,
            reason,
        }
    }

    /// The subsystem the result describes.
    #[must_use]
    pub fn subsystem(&self) -> SubsystemDto {
        self.subsystem
    }

    /// What the subsystem did.
    #[must_use]
    pub fn status(&self) -> SubsystemResultStatusDto {
        self.status
    }

    /// Why the subsystem failed or degraded, when it did.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

/// The category of a field error, on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldErrorKindDto {
    /// The value is invalid and cannot be applied.
    Invalid,
    /// The value is valid but requires a node restart to take effect.
    RestartRequired,
}

/// One structured validation failure tied to a document field, on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldErrorDto {
    field: String,
    reason: String,
    kind: FieldErrorKindDto,
}

impl FieldErrorDto {
    /// Build one field error.
    #[must_use]
    pub fn new(
        field: impl Into<String>,
        reason: impl Into<String>,
        kind: FieldErrorKindDto,
    ) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
            kind,
        }
    }

    /// The dotted path of the offending field.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Why the field was rejected.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Whether the field needs a restart rather than a corrected value.
    #[must_use]
    pub fn kind(&self) -> FieldErrorKindDto {
        self.kind
    }
}

/// The node's structured answer to an [`ApplyConfigPayload`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyConfigResultPayload {
    revision: u64,
    digest: String,
    outcome: ApplyConfigOutcomeDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    applied_revision: Option<u64>,
    #[serde(default)]
    subsystems: Vec<SubsystemResultDto>,
    #[serde(default)]
    restart_required_fields: Vec<String>,
    #[serde(default)]
    field_errors: Vec<FieldErrorDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current_revision: Option<u64>,
    #[serde(default)]
    new_exposure_refused: bool,
}

impl ApplyConfigResultPayload {
    /// Build a result for the pushed `revision` and `digest`.
    #[must_use]
    pub fn new(revision: u64, digest: impl Into<String>, outcome: ApplyConfigOutcomeDto) -> Self {
        Self {
            revision,
            digest: digest.into(),
            outcome,
            applied_revision: None,
            subsystems: Vec::new(),
            restart_required_fields: Vec::new(),
            field_errors: Vec::new(),
            current_revision: None,
            new_exposure_refused: false,
        }
    }

    /// Record the node's resulting applied revision.
    #[must_use]
    pub fn with_applied_revision(mut self, revision: u64) -> Self {
        self.applied_revision = Some(revision);
        self
    }

    /// Attach the per-subsystem results.
    #[must_use]
    pub fn with_subsystems(mut self, subsystems: Vec<SubsystemResultDto>) -> Self {
        self.subsystems = subsystems;
        self
    }

    /// Attach the fields that require a restart.
    #[must_use]
    pub fn with_restart_required_fields(mut self, fields: Vec<String>) -> Self {
        self.restart_required_fields = fields;
        self
    }

    /// Attach the structured field errors.
    #[must_use]
    pub fn with_field_errors(mut self, errors: Vec<FieldErrorDto>) -> Self {
        self.field_errors = errors;
        self
    }

    /// Record the node's current applied revision on a conflict.
    #[must_use]
    pub fn with_current_revision(mut self, revision: u64) -> Self {
        self.current_revision = Some(revision);
        self
    }

    /// Record whether the node refuses new network exposure.
    #[must_use]
    pub fn with_new_exposure_refused(mut self, refused: bool) -> Self {
        self.new_exposure_refused = refused;
        self
    }

    /// The pushed revision the result answers.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The pushed digest the result answers.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// What the node did with the revision.
    #[must_use]
    pub fn outcome(&self) -> ApplyConfigOutcomeDto {
        self.outcome
    }

    /// The node's resulting applied revision, when one exists.
    #[must_use]
    pub fn applied_revision(&self) -> Option<u64> {
        self.applied_revision
    }

    /// The per-subsystem results.
    #[must_use]
    pub fn subsystems(&self) -> &[SubsystemResultDto] {
        &self.subsystems
    }

    /// The fields in the rejected document that require a restart.
    #[must_use]
    pub fn restart_required_fields(&self) -> &[String] {
        &self.restart_required_fields
    }

    /// The structured field errors.
    #[must_use]
    pub fn field_errors(&self) -> &[FieldErrorDto] {
        &self.field_errors
    }

    /// The node's current applied revision, set on a stale conflict.
    #[must_use]
    pub fn current_revision(&self) -> Option<u64> {
        self.current_revision
    }

    /// Whether the node refuses new network exposure.
    #[must_use]
    pub fn new_exposure_refused(&self) -> bool {
        self.new_exposure_refused
    }
}

fn require_text(field: &'static str, value: &str) -> Result<(), ProtocolError> {
    if value.trim().is_empty() {
        return Err(ProtocolError::Malformed(format!(
            "`{field}` must not be blank"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::control::{ControlKind, ControlMessage};

    fn document() -> DesiredConfigDto {
        DesiredConfigDto::new(
            vec![
                DataRootDto::new(
                    "volumes",
                    "/srv/volumes",
                    vec![DataRootPurposeDto::Volumes, DataRootPurposeDto::Backups],
                    Some(1_000),
                )
                .expect("a valid root"),
            ],
            vec![PoolSpecDto::new("default", "volumes", "dir").expect("a valid pool")],
            vec![
                NetworkSpecDto::new("private", "10.10.0.0/24", Some("10.10.0.1".to_owned()))
                    .expect("a valid network"),
            ],
            FirewallConfigDto::new("eth0", true, FirewallTogglesDto::new(true, false))
                .expect("a valid firewall"),
            FeaturesConfigDto::new(UpnpConfigDto::new(true, 60)),
        )
    }

    fn round_trip(kind: ControlKind, payload: &impl serde::Serialize) -> ControlMessage {
        let message = ControlMessage::from_payload(kind, payload).expect("a control message");
        let encoded = message.encode().expect("encodes");
        ControlMessage::decode(&encoded).expect("decodes")
    }

    #[test]
    fn apply_config_payload_round_trips_inside_a_control_message() {
        let payload = ApplyConfigPayload::new(4, "digest-4", document());
        let decoded = round_trip(ControlKind::ApplyConfig, &payload);

        assert_eq!(decoded.kind(), ControlKind::ApplyConfig);
        let typed = decoded
            .payload_as::<ApplyConfigPayload>()
            .expect("typed apply config");
        assert_eq!(typed, payload);
        assert_eq!(typed.revision(), 4);
        assert_eq!(typed.digest(), "digest-4");
        assert_eq!(typed.document().data_roots()[0].purposes().len(), 2);
        assert_eq!(typed.document().networks()[0].gateway(), Some("10.10.0.1"));
    }

    #[test]
    fn apply_config_result_round_trips_every_outcome_shape() {
        let field = FieldErrorDto::new(
            "pools[0].driver",
            "changing the driver requires a restart",
            FieldErrorKindDto::RestartRequired,
        );
        let results = vec![
            ApplyConfigResultPayload::new(4, "digest-4", ApplyConfigOutcomeDto::Applied)
                .with_applied_revision(4)
                .with_subsystems(vec![SubsystemResultDto::new(
                    SubsystemDto::DataRoots,
                    SubsystemResultStatusDto::Applied,
                    None,
                )]),
            ApplyConfigResultPayload::new(4, "digest-4", ApplyConfigOutcomeDto::Unchanged)
                .with_applied_revision(4),
            ApplyConfigResultPayload::new(5, "digest-5", ApplyConfigOutcomeDto::Rejected)
                .with_field_errors(vec![field.clone()])
                .with_restart_required_fields(vec!["pools[0].driver".to_owned()]),
            ApplyConfigResultPayload::new(5, "digest-5", ApplyConfigOutcomeDto::Failed)
                .with_subsystems(vec![SubsystemResultDto::new(
                    SubsystemDto::Firewall,
                    SubsystemResultStatusDto::Failed,
                    Some("nftables unavailable".to_owned()),
                )])
                .with_new_exposure_refused(true),
            ApplyConfigResultPayload::new(3, "digest-3", ApplyConfigOutcomeDto::Conflict)
                .with_applied_revision(6)
                .with_current_revision(6),
        ];

        for result in results {
            let decoded = round_trip(ControlKind::ApplyConfigResult, &result);
            assert_eq!(decoded.kind(), ControlKind::ApplyConfigResult);
            let typed = decoded
                .payload_as::<ApplyConfigResultPayload>()
                .expect("typed apply result");
            assert_eq!(typed, result);
        }
    }

    #[test]
    fn apply_config_payloads_reject_unknown_fields_and_malformed_shapes() {
        let extra = ControlMessage::new(
            ControlKind::ApplyConfig,
            json!({
                "revision": 1,
                "digest": "d",
                "document": {
                    "data_roots": [],
                    "pools": [],
                    "networks": [],
                    "firewall": { "uplink": "eth0", "enabled": false, "toggles": { "nat": false, "forwarding": false } },
                    "features": { "upnp": { "enabled": false, "max_ttl_seconds": 0 } },
                    "extra": true
                }
            }),
        )
        .expect("a control message");
        assert!(extra.payload_as::<ApplyConfigPayload>().is_err());

        let missing = ControlMessage::new(
            ControlKind::ApplyConfig,
            json!({ "revision": 1, "digest": "d" }),
        )
        .expect("a control message");
        assert!(missing.payload_as::<ApplyConfigPayload>().is_err());

        let extra_result = ControlMessage::new(
            ControlKind::ApplyConfigResult,
            json!({ "revision": 1, "digest": "d", "outcome": "applied", "extra": true }),
        )
        .expect("a control message");
        assert!(
            extra_result
                .payload_as::<ApplyConfigResultPayload>()
                .is_err()
        );

        assert!(DataRootDto::new(" ", "/srv", vec![DataRootPurposeDto::Volumes], None).is_err());
        assert!(DataRootDto::new("volumes", " ", vec![DataRootPurposeDto::Volumes], None).is_err());
        assert!(DataRootDto::new("volumes", "/srv", Vec::new(), None).is_err());
        assert!(PoolSpecDto::new("default", "volumes", " ").is_err());
        assert!(NetworkSpecDto::new("private", " ", None).is_err());
        assert!(NetworkSpecDto::new("private", "10.0.0.0/24", Some(" ".to_owned())).is_err());
        assert!(FirewallConfigDto::new(" ", false, FirewallTogglesDto::new(false, false)).is_err());
    }

    #[test]
    fn config_wire_names_are_stable_snake_case() {
        assert_eq!(ApplyConfigOutcomeDto::Conflict.as_str(), "conflict");
        assert_eq!(ApplyConfigOutcomeDto::Unchanged.as_str(), "unchanged");
        assert_eq!(SubsystemDto::DataRoots.as_str(), "data_roots");
        assert_eq!(DataRootPurposeDto::Temp.as_str(), "temp");
        assert_eq!(
            serde_json::to_value(FieldErrorKindDto::RestartRequired).expect("serializes"),
            json!("restart_required")
        );
        assert_eq!(
            serde_json::to_value(SubsystemResultStatusDto::Degraded).expect("serializes"),
            json!("degraded")
        );
    }
}
