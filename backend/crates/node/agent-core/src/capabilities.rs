//! Capability snapshot keyed by scope and operation, plus the readiness overlay.

use std::collections::BTreeMap;

use crate::kind::InstanceKind;

/// Where a capability applies: the node as a whole or one instance kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityScope {
    /// A node-level operation.
    Node,
    /// An operation on instances of one kind.
    Instance(InstanceKind),
}

impl CapabilityScope {
    /// Every scope, in snapshot order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [
            Self::Node,
            Self::Instance(InstanceKind::Vm),
            Self::Instance(InstanceKind::Container),
            Self::Instance(InstanceKind::Game),
        ]
    }

    /// The stable name the protocol and logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Instance(kind) => kind.as_str(),
        }
    }
}

/// One operation a capability snapshot reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityOperation {
    /// Provision a new instance.
    InstanceCreate,
    /// Remove an instance.
    InstanceDelete,
    /// Power an instance on, off, or restart it.
    InstancePower,
    /// Read an instance's state.
    InstanceStatus,
    /// Read an instance's resource usage.
    InstanceStats,
    /// Attach a live console to an instance.
    Console,
    /// Open a VNC session.
    Vnc,
    /// List, download, and delete templates and ISOs.
    Media,
    /// List the curated OS image catalog.
    OsImages,
    /// Pools, volumes, disk resizing, orphans, SMART, and RAID.
    Storage,
    /// Rebuild, clone, rescue, resize, and migrate.
    Lifecycle,
    /// Firewall, VPC, DHCP, and bandwidth operations.
    Network,
    /// USB and PCI passthrough devices.
    Passthrough,
    /// Run a non-interactive command inside an instance.
    Exec,
    /// Per-instance file operations.
    Files,
    /// Backup archives.
    Backups,
    /// Export and import an instance.
    Transfers,
    /// Node-level per-instance firewall rules.
    Firewall,
    /// Node-level dynamic port mappings.
    DynamicMapping,
    /// Host system information.
    SystemInfo,
    /// Host diagnostics and log lines.
    Diagnostics,
}

impl CapabilityOperation {
    /// Every operation, in snapshot order.
    #[must_use]
    pub fn all() -> [Self; 21] {
        [
            Self::InstanceCreate,
            Self::InstanceDelete,
            Self::InstancePower,
            Self::InstanceStatus,
            Self::InstanceStats,
            Self::Console,
            Self::Vnc,
            Self::Media,
            Self::OsImages,
            Self::Storage,
            Self::Lifecycle,
            Self::Network,
            Self::Passthrough,
            Self::Exec,
            Self::Files,
            Self::Backups,
            Self::Transfers,
            Self::Firewall,
            Self::DynamicMapping,
            Self::SystemInfo,
            Self::Diagnostics,
        ]
    }

    /// The operations every [`InstanceProvider`](crate::provider::InstanceProvider)
    /// serves through its base trait.
    #[must_use]
    pub fn base_operations() -> [Self; 6] {
        [
            Self::InstanceCreate,
            Self::InstanceDelete,
            Self::InstancePower,
            Self::InstanceStatus,
            Self::InstanceStats,
            Self::Console,
        ]
    }

    /// The stable `snake_case` name the protocol and logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InstanceCreate => "instance_create",
            Self::InstanceDelete => "instance_delete",
            Self::InstancePower => "instance_power",
            Self::InstanceStatus => "instance_status",
            Self::InstanceStats => "instance_stats",
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::Media => "media",
            Self::OsImages => "os_images",
            Self::Storage => "storage",
            Self::Lifecycle => "lifecycle",
            Self::Network => "network",
            Self::Passthrough => "passthrough",
            Self::Exec => "exec",
            Self::Files => "files",
            Self::Backups => "backups",
            Self::Transfers => "transfers",
            Self::Firewall => "firewall",
            Self::DynamicMapping => "dynamic_mapping",
            Self::SystemInfo => "system_info",
            Self::Diagnostics => "diagnostics",
        }
    }
}

/// The capability operations a provider declares it serves for its kinds.
///
/// The registry intersects a declaration with the handlers the provider
/// actually implements: a declared operation without a handler stays
/// unsupported, and an implemented operation left out of the declaration is not
/// advertised and is refused when called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderDeclaration {
    kinds: Vec<InstanceKind>,
    operations: Vec<CapabilityOperation>,
}

impl ProviderDeclaration {
    /// Build a declaration for `kinds` serving `operations`.
    ///
    /// Duplicate kinds and operations are collapsed, preserving order.
    #[must_use]
    pub fn new(kinds: &[InstanceKind], operations: &[CapabilityOperation]) -> Self {
        let mut unique_kinds = Vec::new();
        for kind in kinds {
            if !unique_kinds.contains(kind) {
                unique_kinds.push(*kind);
            }
        }
        let mut unique_operations = Vec::new();
        for operation in operations {
            if !unique_operations.contains(operation) {
                unique_operations.push(*operation);
            }
        }
        Self {
            kinds: unique_kinds,
            operations: unique_operations,
        }
    }

    /// The kinds the declaration covers.
    #[must_use]
    pub fn kinds(&self) -> &[InstanceKind] {
        &self.kinds
    }

    /// The operations the provider declares.
    #[must_use]
    pub fn operations(&self) -> &[CapabilityOperation] {
        &self.operations
    }

    /// Whether the declaration includes `operation`.
    #[must_use]
    pub fn declares(&self, operation: CapabilityOperation) -> bool {
        self.operations.contains(&operation)
    }

    /// Consume the declaration into its kinds and operations.
    #[must_use]
    pub fn into_parts(self) -> (Vec<InstanceKind>, Vec<CapabilityOperation>) {
        (self.kinds, self.operations)
    }
}

/// What a node can do for one scope and operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityState {
    /// The node has a handler and reports no obstacle.
    Ready,
    /// A handler exists but the operation cannot run right now.
    Unavailable {
        /// Why the operation cannot run.
        reason: String,
    },
    /// No handler serves the operation for this scope.
    Unsupported,
}

impl CapabilityState {
    /// Whether the operation can run.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    /// Whether no handler serves the operation.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Why the operation is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Unavailable { reason } => Some(reason),
            Self::Ready | Self::Unsupported => None,
        }
    }
}

/// The node's capabilities, keyed by scope and operation.
///
/// The map holds an entry for every scope and operation, including the ones
/// reported as [`CapabilityState::Unsupported`], so the panel can show exactly
/// what the node can and cannot do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilitySnapshot {
    entries: BTreeMap<(CapabilityScope, CapabilityOperation), CapabilityState>,
}

impl CapabilitySnapshot {
    /// Build a snapshot from the computed entries.
    pub(crate) fn from_entries(
        entries: BTreeMap<(CapabilityScope, CapabilityOperation), CapabilityState>,
    ) -> Self {
        Self { entries }
    }

    /// The state of one scope and operation.
    #[must_use]
    pub fn get(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> Option<&CapabilityState> {
        self.entries.get(&(scope, operation))
    }

    /// Whether the operation is ready for the scope.
    #[must_use]
    pub fn is_ready(&self, scope: CapabilityScope, operation: CapabilityOperation) -> bool {
        self.get(scope, operation)
            .is_some_and(CapabilityState::is_ready)
    }

    /// Every entry, ordered by scope and operation.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (&(CapabilityScope, CapabilityOperation), &CapabilityState)> {
        self.entries.iter()
    }

    /// How many entries the snapshot holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the snapshot has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<'a> IntoIterator for &'a CapabilitySnapshot {
    type Item = (
        &'a (CapabilityScope, CapabilityOperation),
        &'a CapabilityState,
    );
    type IntoIter = std::collections::btree_map::Iter<
        'a,
        (CapabilityScope, CapabilityOperation),
        CapabilityState,
    >;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

/// Live conditions that make a supported operation unavailable.
///
/// Readiness only applies to operations a registered handler supports; an
/// operation without a handler stays [`CapabilityState::Unsupported`].
pub trait ReadinessSource: Send + Sync {
    /// The reason the operation cannot run, or `None` when it can.
    fn unavailability(
        &self,
        scope: &CapabilityScope,
        operation: CapabilityOperation,
    ) -> Option<String>;
}

/// A readiness source that reports nothing unavailable.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoReadiness;

impl ReadinessSource for NoReadiness {
    fn unavailability(
        &self,
        _scope: &CapabilityScope,
        _operation: CapabilityOperation,
    ) -> Option<String> {
        None
    }
}

/// A readiness source built from explicit entries, for tests and late wiring.
#[derive(Debug, Clone, Default)]
pub struct ReadinessOverlay {
    entries: BTreeMap<(CapabilityScope, CapabilityOperation), String>,
}

impl ReadinessOverlay {
    /// An empty overlay; every supported operation stays ready.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark one scope and operation unavailable with a reason.
    #[must_use]
    pub fn mark(
        mut self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
        reason: impl Into<String>,
    ) -> Self {
        self.entries.insert((scope, operation), reason.into());
        self
    }

    /// Build an overlay from `(scope, operation, reason)` entries.
    #[must_use]
    pub fn from_entries(
        entries: impl IntoIterator<Item = (CapabilityScope, CapabilityOperation, String)>,
    ) -> Self {
        let mut overlay = Self::new();
        for (scope, operation, reason) in entries {
            overlay.entries.insert((scope, operation), reason);
        }
        overlay
    }
}

impl ReadinessSource for ReadinessOverlay {
    fn unavailability(
        &self,
        scope: &CapabilityScope,
        operation: CapabilityOperation,
    ) -> Option<String> {
        self.entries.get(&(*scope, operation)).cloned()
    }
}

/// A readiness source backed by a closure, for tests and late wiring.
pub struct ClosureReadiness<F>(F);

impl<F> ClosureReadiness<F>
where
    F: Fn(&CapabilityScope, CapabilityOperation) -> Option<String> + Send + Sync,
{
    /// Wrap a readiness closure.
    #[must_use]
    pub fn new(source: F) -> Self {
        Self(source)
    }
}

impl<F> ReadinessSource for ClosureReadiness<F>
where
    F: Fn(&CapabilityScope, CapabilityOperation) -> Option<String> + Send + Sync,
{
    fn unavailability(
        &self,
        scope: &CapabilityScope,
        operation: CapabilityOperation,
    ) -> Option<String> {
        (self.0)(scope, operation)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::capabilities::{
        CapabilityOperation, CapabilityScope, CapabilityState, ClosureReadiness, NoReadiness,
        ReadinessOverlay, ReadinessSource,
    };
    use crate::firewall::MockInstanceFirewall;
    use crate::kind::InstanceKind;
    use crate::mock::MockProvider;
    use crate::registry::ProviderRegistry;
    use crate::runtime::NodeRuntime;
    use crate::testing::FakeProvider;

    fn runtime_with_mock(kinds: &[InstanceKind]) -> NodeRuntime {
        let mut registry = ProviderRegistry::new();
        registry
            .register_with_capabilities(Arc::new(MockProvider::serving(kinds)))
            .expect("free kinds");
        NodeRuntime::new(Arc::new(registry))
    }

    fn runtime_with_fake(kinds: &[InstanceKind]) -> NodeRuntime {
        let mut registry = ProviderRegistry::new();
        registry
            .register_with_capabilities(Arc::new(FakeProvider::serving(kinds)))
            .expect("free kinds");
        NodeRuntime::new(Arc::new(registry))
    }

    fn runtime_with_plain_fake(kinds: &[InstanceKind]) -> NodeRuntime {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(kinds)))
            .expect("free kinds");
        NodeRuntime::new(Arc::new(registry))
    }

    #[test]
    fn the_snapshot_contains_every_scope_and_operation() {
        let snapshot = runtime_with_mock(&[InstanceKind::Vm]).capabilities();

        for scope in CapabilityScope::all() {
            for operation in CapabilityOperation::all() {
                assert!(
                    snapshot.get(scope, operation).is_some(),
                    "{scope:?} {operation:?}"
                );
            }
        }
        assert_eq!(
            snapshot.len(),
            CapabilityScope::all().len() * CapabilityOperation::all().len()
        );
        assert!(!snapshot.is_empty());
    }

    #[test]
    fn scopes_and_operations_have_stable_names() {
        assert_eq!(CapabilityScope::Node.as_str(), "node");
        assert_eq!(CapabilityScope::Instance(InstanceKind::Vm).as_str(), "vm");
        assert_eq!(
            CapabilityScope::Instance(InstanceKind::Container).as_str(),
            "container"
        );
        assert_eq!(
            CapabilityScope::Instance(InstanceKind::Game).as_str(),
            "game"
        );

        let names: Vec<&str> = CapabilityOperation::all()
            .iter()
            .map(CapabilityOperation::as_str)
            .collect();
        for expected in [
            "instance_create",
            "instance_delete",
            "instance_power",
            "instance_status",
            "instance_stats",
            "console",
            "vnc",
            "media",
            "os_images",
            "storage",
            "lifecycle",
            "network",
            "passthrough",
            "exec",
            "files",
            "backups",
            "transfers",
            "firewall",
            "dynamic_mapping",
            "system_info",
            "diagnostics",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
    }

    #[test]
    fn a_plain_provider_reports_base_operations_and_unsupported_capabilities() {
        let snapshot = runtime_with_plain_fake(&[InstanceKind::Vm]).capabilities();
        let vm = CapabilityScope::Instance(InstanceKind::Vm);

        for operation in [
            CapabilityOperation::InstanceCreate,
            CapabilityOperation::InstanceDelete,
            CapabilityOperation::InstancePower,
            CapabilityOperation::InstanceStatus,
            CapabilityOperation::InstanceStats,
            CapabilityOperation::Console,
        ] {
            assert_eq!(
                snapshot.get(vm, operation),
                Some(&CapabilityState::Ready),
                "{operation:?}"
            );
        }
        for operation in [
            CapabilityOperation::Vnc,
            CapabilityOperation::Media,
            CapabilityOperation::OsImages,
            CapabilityOperation::Storage,
            CapabilityOperation::Lifecycle,
            CapabilityOperation::Network,
            CapabilityOperation::Passthrough,
            CapabilityOperation::Exec,
            CapabilityOperation::Files,
            CapabilityOperation::Backups,
            CapabilityOperation::Transfers,
        ] {
            assert_eq!(
                snapshot.get(vm, operation),
                Some(&CapabilityState::Unsupported),
                "{operation:?}"
            );
        }
        for operation in CapabilityOperation::all() {
            assert_eq!(
                snapshot.get(
                    CapabilityScope::Instance(InstanceKind::Container),
                    operation
                ),
                Some(&CapabilityState::Unsupported),
                "{operation:?}"
            );
        }
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::SystemInfo),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::Diagnostics),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::InstanceCreate),
            Some(&CapabilityState::Unsupported)
        );
    }

    #[test]
    fn a_capability_provider_reports_its_operations_ready() {
        let snapshot = runtime_with_mock(&[InstanceKind::Vm]).capabilities();
        let vm = CapabilityScope::Instance(InstanceKind::Vm);

        for operation in [
            CapabilityOperation::InstanceCreate,
            CapabilityOperation::InstanceDelete,
            CapabilityOperation::InstancePower,
            CapabilityOperation::InstanceStatus,
            CapabilityOperation::InstanceStats,
            CapabilityOperation::Console,
            CapabilityOperation::Vnc,
            CapabilityOperation::Media,
            CapabilityOperation::OsImages,
            CapabilityOperation::Storage,
            CapabilityOperation::Lifecycle,
            CapabilityOperation::Network,
            CapabilityOperation::Passthrough,
            CapabilityOperation::Exec,
            CapabilityOperation::Files,
            CapabilityOperation::Backups,
            CapabilityOperation::Transfers,
        ] {
            assert_eq!(
                snapshot.get(vm, operation),
                Some(&CapabilityState::Ready),
                "{operation:?}"
            );
        }
        assert_eq!(
            snapshot.get(
                CapabilityScope::Instance(InstanceKind::Game),
                CapabilityOperation::InstanceCreate
            ),
            Some(&CapabilityState::Unsupported)
        );
    }

    #[test]
    fn a_provider_whose_traits_declare_no_support_reports_unsupported() {
        let snapshot = runtime_with_fake(&[InstanceKind::Vm]).capabilities();
        let vm = CapabilityScope::Instance(InstanceKind::Vm);

        assert_eq!(
            snapshot.get(vm, CapabilityOperation::InstanceCreate),
            Some(&CapabilityState::Ready)
        );
        for operation in [
            CapabilityOperation::Vnc,
            CapabilityOperation::Media,
            CapabilityOperation::OsImages,
            CapabilityOperation::Storage,
            CapabilityOperation::Lifecycle,
            CapabilityOperation::Network,
            CapabilityOperation::Passthrough,
            CapabilityOperation::Exec,
            CapabilityOperation::Files,
            CapabilityOperation::Backups,
            CapabilityOperation::Transfers,
        ] {
            assert_eq!(
                snapshot.get(vm, operation),
                Some(&CapabilityState::Unsupported),
                "{operation:?}"
            );
        }
    }

    #[test]
    fn a_readiness_overlay_marks_only_its_scope_and_operation() {
        let readiness = ReadinessOverlay::new().mark(
            CapabilityScope::Instance(InstanceKind::Vm),
            CapabilityOperation::InstanceCreate,
            "KVM is absent",
        );
        let runtime = runtime_with_mock(&[InstanceKind::Vm, InstanceKind::Container])
            .with_readiness(Arc::new(readiness));
        let snapshot = runtime.capabilities();
        let vm = CapabilityScope::Instance(InstanceKind::Vm);
        let container = CapabilityScope::Instance(InstanceKind::Container);

        assert_eq!(
            snapshot.get(vm, CapabilityOperation::InstanceCreate),
            Some(&CapabilityState::Unavailable {
                reason: "KVM is absent".to_owned(),
            })
        );
        assert_eq!(
            snapshot.get(container, CapabilityOperation::InstanceCreate),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot.get(vm, CapabilityOperation::InstancePower),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot.get(vm, CapabilityOperation::Media),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot
                .get(vm, CapabilityOperation::InstanceCreate)
                .and_then(CapabilityState::reason),
            Some("KVM is absent")
        );
    }

    #[test]
    fn a_readiness_overlay_never_overrides_unsupported() {
        let readiness = ReadinessOverlay::new()
            .mark(
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::Media,
                "KVM is absent",
            )
            .mark(
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::Files,
                "no files",
            );
        let runtime =
            runtime_with_plain_fake(&[InstanceKind::Vm]).with_readiness(Arc::new(readiness));
        let snapshot = runtime.capabilities();
        let vm = CapabilityScope::Instance(InstanceKind::Vm);

        assert_eq!(
            snapshot.get(vm, CapabilityOperation::Media),
            Some(&CapabilityState::Unsupported)
        );
        assert_eq!(
            snapshot.get(vm, CapabilityOperation::Files),
            Some(&CapabilityState::Unsupported)
        );
    }

    #[test]
    fn node_firewall_is_unavailable_without_a_firewall_and_ready_with_one() {
        let runtime = runtime_with_mock(&[InstanceKind::Vm]);
        let snapshot = runtime.capabilities();
        let unavailable = CapabilityState::Unavailable {
            reason: "no firewall provider is attached".to_owned(),
        };
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::Firewall),
            Some(&unavailable)
        );
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::DynamicMapping),
            Some(&unavailable)
        );

        let with_firewall = runtime.with_firewall(Arc::new(MockInstanceFirewall::default()));
        let snapshot = with_firewall.capabilities();
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::Firewall),
            Some(&CapabilityState::Ready)
        );
        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::DynamicMapping),
            Some(&CapabilityState::Ready)
        );
    }

    #[test]
    fn a_readiness_overlay_can_be_built_from_entries() {
        let overlay = ReadinessOverlay::from_entries([(
            CapabilityScope::Node,
            CapabilityOperation::Diagnostics,
            "log collector is down".to_owned(),
        )]);
        let runtime = runtime_with_mock(&[InstanceKind::Vm]).with_readiness(Arc::new(overlay));
        let snapshot = runtime.capabilities();

        assert_eq!(
            snapshot.get(CapabilityScope::Node, CapabilityOperation::Diagnostics),
            Some(&CapabilityState::Unavailable {
                reason: "log collector is down".to_owned(),
            })
        );
    }

    #[test]
    fn a_closure_readiness_source_reports_the_same_state() {
        let readiness = ClosureReadiness::new(|scope, operation| {
            (*scope == CapabilityScope::Instance(InstanceKind::Vm)
                && operation == CapabilityOperation::Vnc)
                .then(|| "VNC is disabled".to_owned())
        });
        let runtime = runtime_with_mock(&[InstanceKind::Vm]).with_readiness(Arc::new(readiness));
        let snapshot = runtime.capabilities();

        assert_eq!(
            snapshot.get(
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::Vnc
            ),
            Some(&CapabilityState::Unavailable {
                reason: "VNC is disabled".to_owned(),
            })
        );
    }

    #[test]
    fn the_default_readiness_source_reports_nothing_unavailable() {
        let readiness = NoReadiness;
        assert_eq!(
            readiness.unavailability(&CapabilityScope::Node, CapabilityOperation::SystemInfo),
            None
        );
    }

    #[test]
    fn the_snapshot_iterates_in_a_deterministic_order() {
        let runtime = runtime_with_mock(&[InstanceKind::Vm, InstanceKind::Container]);
        let first: Vec<(CapabilityScope, CapabilityOperation)> =
            runtime.capabilities().iter().map(|(key, _)| *key).collect();
        let second: Vec<(CapabilityScope, CapabilityOperation)> =
            runtime.capabilities().iter().map(|(key, _)| *key).collect();

        assert_eq!(first, second);
        let mut sorted = first.clone();
        sorted.sort_unstable();
        assert_eq!(first, sorted);
        assert_eq!(
            first[0],
            (CapabilityScope::Node, CapabilityOperation::InstanceCreate)
        );
    }

    #[test]
    fn mock_provider_every_kind_reports_every_operation_ready() {
        let mut registry = ProviderRegistry::new();
        registry
            .register_with_capabilities(Arc::new(MockProvider::every_kind()))
            .expect("free kinds");
        let snapshot = NodeRuntime::new(Arc::new(registry)).capabilities();

        for kind in InstanceKind::all() {
            let scope = CapabilityScope::Instance(kind);
            for operation in CapabilityOperation::all() {
                assert_eq!(
                    snapshot.get(scope, operation),
                    Some(&CapabilityState::Ready),
                    "{kind} {operation:?}"
                );
            }
        }
    }

    #[test]
    fn a_declared_mock_reports_every_operation_ready() {
        let provider = Arc::new(MockProvider::every_kind());
        let declaration = provider.declaration();
        let mut registry = ProviderRegistry::new();
        registry
            .register_declared(provider, declaration)
            .expect("free kinds");
        let snapshot = NodeRuntime::new(Arc::new(registry)).capabilities();

        for kind in InstanceKind::all() {
            let scope = CapabilityScope::Instance(kind);
            for operation in CapabilityOperation::all() {
                assert_eq!(
                    snapshot.get(scope, operation),
                    Some(&CapabilityState::Ready),
                    "{kind} {operation:?}"
                );
            }
        }
    }
}
