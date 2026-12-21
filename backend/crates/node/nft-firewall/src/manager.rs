//! Serialized nftables apply/rollback manager implementing the node firewall port.

use crate::command::{CommandOutput, CommandRunner};
use crate::render::{TABLE, render, restore_script};
use crate::state::FirewallState;
use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget, ValidatedRule,
};
use agent_core::network::FirewallRuleSpec;
use async_trait::async_trait;
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use node_config::{BootstrapConfig, ConfigHandle, ConfigSnapshot};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

/// The nftables table listing command.
const LIST_ARGS: [&str; 4] = ["list", "table", "inet", "leaf"];
/// The nftables apply command.
const APPLY_ARGS: [&str; 2] = ["-f", "-"];
/// The egress interface used when neither the snapshot nor a caller names one.
const DEFAULT_UPLINK: &str = "eth0";
/// The node firewall manager.
pub struct NftFirewallManager {
    state: Mutex<FirewallState>,
    runner: Arc<dyn CommandRunner>,
    clock: Arc<dyn Clock>,
    config: ConfigHandle,
    fallback_uplink: String,
    uplink_override: Mutex<Option<UplinkOverride>>,
    state_path: Option<PathBuf>,
}

/// An explicit uplink applied through [`NftFirewallManager::apply_desired_state`],
/// remembered only for the snapshot revision it was applied against.
#[derive(Debug, Clone)]
struct UplinkOverride {
    revision: u64,
    digest: String,
    uplink: String,
}

impl NftFirewallManager {
    /// Build a manager over a command runner and clock.
    #[must_use]
    pub fn new(runner: Arc<dyn CommandRunner>, clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Mutex::new(FirewallState::new()),
            runner,
            clock,
            config: ConfigHandle::new(ConfigSnapshot::from_bootstrap(BootstrapConfig::default())),
            fallback_uplink: DEFAULT_UPLINK.to_owned(),
            uplink_override: Mutex::new(None),
            state_path: None,
        }
    }

    /// Use `clock` and the host clock by default.
    #[must_use]
    pub fn system(runner: Arc<dyn CommandRunner>) -> Self {
        Self::new(runner, Arc::new(SystemClock))
    }

    /// Read the uplink from `config` on every apply and reapply.
    #[must_use]
    pub fn with_config(mut self, config: ConfigHandle) -> Self {
        self.config = config;
        self.uplink_override = Mutex::new(None);
        self
    }

    /// Set the egress interface used for source NAT when the configuration
    /// snapshot carries no desired firewall uplink.
    #[must_use]
    pub fn with_uplink(mut self, uplink: impl Into<String>) -> Self {
        self.fallback_uplink = uplink.into();
        self.uplink_override = Mutex::new(None);
        self
    }

    /// Load persisted state from `path` when it exists and save mutations there.
    #[must_use]
    pub fn with_state_path(mut self, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(state) = serde_json::from_str::<FirewallState>(&text)
        {
            self.state = Mutex::new(state);
        }
        self.state_path = Some(path);
        self
    }

    /// Read the state persisted at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the file exists but cannot be
    /// read or decoded.
    pub fn load_state(path: &Path) -> Result<FirewallState, DomainError> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| DomainError::unavailable(format!("firewall state: {error}"))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(FirewallState::new()),
            Err(error) => Err(DomainError::unavailable(format!("firewall state: {error}"))),
        }
    }

    /// The current rendered nftables script.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the uplink name is invalid.
    pub async fn script(&self) -> Result<String, DomainError> {
        let state = self.state.lock().await;
        let uplink = self.current_uplink().await;
        render(&state, &uplink)
    }

    /// The current egress interface used for source NAT.
    pub async fn uplink(&self) -> String {
        self.current_uplink().await
    }

    /// Resolve the uplink from the current snapshot, an explicit apply against
    /// that same snapshot, or the construction fallback.
    async fn current_uplink(&self) -> String {
        let snapshot = self.config.current();
        let override_uplink = self
            .uplink_override
            .lock()
            .await
            .as_ref()
            .filter(|override_uplink| {
                override_uplink.revision == snapshot.applied_revision()
                    && override_uplink.digest == snapshot.applied_digest()
            })
            .map(|override_uplink| override_uplink.uplink.clone());
        if let Some(uplink) = override_uplink {
            return uplink;
        }
        snapshot.desired().map_or_else(
            || self.fallback_uplink.clone(),
            |desired| desired.firewall().uplink().to_owned(),
        )
    }

    /// A copy of the current firewall state.
    pub async fn state_snapshot(&self) -> FirewallState {
        self.state.lock().await.clone()
    }

    /// Replace the whole firewall state and uplink in one atomic apply.
    ///
    /// The previous table is snapshotted before the new script runs, verified
    /// after it applies, and restored on any failure so last-known-good
    /// filtering stays in place. The in-memory state and uplink change only
    /// after the new table is verified and persisted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the uplink or a rule is
    /// invalid, and [`DomainError::Unavailable`] when nftables cannot be used.
    pub async fn apply_desired_state(
        &self,
        uplink: &str,
        state: FirewallState,
    ) -> Result<(), DomainError> {
        crate::render::validate_uplink(uplink)?;
        let mut guard = self.state.lock().await;
        let mut next = state;
        let now = self.now_ms();
        next.prune_expired(now);
        for entry in next.instances.values() {
            for rule in &entry.rules {
                ValidatedRule::parse(rule)?;
            }
        }
        let script = render(&next, uplink)?;
        self.apply_script_atomically(&script).await?;
        self.save(&next)?;
        let snapshot = self.config.current();
        *self.uplink_override.lock().await = Some(UplinkOverride {
            revision: snapshot.applied_revision(),
            digest: snapshot.applied_digest().to_owned(),
            uplink: uplink.to_owned(),
        });
        *guard = next;
        Ok(())
    }

    /// Re-apply the current state to restore enforcement after a failure.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the current state cannot be
    /// rendered, and [`DomainError::Unavailable`] when nftables cannot be used.
    pub async fn reapply(&self) -> Result<(), DomainError> {
        let guard = self.state.lock().await;
        let uplink = self.current_uplink().await;
        let script = render(&guard, &uplink)?;
        self.apply_script_atomically(&script).await
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.clock.now().as_millisecond()).unwrap_or(0)
    }

    fn save(&self, state: &FirewallState) -> Result<(), DomainError> {
        let Some(path) = &self.state_path else {
            return Ok(());
        };
        let text = serde_json::to_string_pretty(state)
            .map_err(|error| DomainError::unavailable(format!("firewall state: {error}")))?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|error| DomainError::unavailable(format!("firewall state: {error}")))?;
        }
        std::fs::write(path, text)
            .map_err(|error| DomainError::unavailable(format!("firewall state: {error}")))
    }

    async fn mutate<T>(
        &self,
        operation: impl FnOnce(&mut FirewallState, u64) -> Result<T, DomainError>,
    ) -> Result<T, DomainError> {
        let mut guard = self.state.lock().await;
        let now = self.now_ms();
        let mut next = guard.clone();
        next.prune_expired(now);
        let output = operation(&mut next, now)?;
        if next != *guard {
            self.apply_state(&next).await?;
            self.save(&next)?;
            *guard = next;
        }
        Ok(output)
    }

    async fn apply_state(&self, state: &FirewallState) -> Result<(), DomainError> {
        let uplink = self.current_uplink().await;
        let script = render(state, &uplink)?;
        self.apply_script_atomically(&script).await
    }

    async fn apply_script_atomically(&self, script: &str) -> Result<(), DomainError> {
        let snapshot = self.snapshot().await?;
        if let Err(error) = self.apply_script(script).await {
            let _ = self.restore(&snapshot).await;
            return Err(error);
        }
        if let Err(error) = self.snapshot().await {
            let _ = self.restore(&snapshot).await;
            return Err(error);
        }
        Ok(())
    }

    async fn snapshot(&self) -> Result<String, DomainError> {
        let output = self
            .runner
            .run("nft", &strings(&LIST_ARGS), None)
            .await
            .map_err(unavailable)?;
        if output.status == 0 {
            return Ok(output.stdout);
        }
        if table_missing(&output) {
            return Ok(String::new());
        }
        Err(nft_failure(&output))
    }

    async fn apply_script(&self, script: &str) -> Result<(), DomainError> {
        let output = self
            .runner
            .run("nft", &strings(&APPLY_ARGS), Some(script.to_owned()))
            .await
            .map_err(unavailable)?;
        if output.status == 0 {
            return Ok(());
        }
        Err(nft_failure(&output))
    }

    async fn restore(&self, snapshot: &str) -> Result<(), DomainError> {
        let script = restore_script(snapshot);
        self.apply_script(&script).await
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn unavailable(error: DomainError) -> DomainError {
    match error {
        DomainError::Unavailable(reason) => {
            DomainError::unavailable(format!("node firewall ({reason})"))
        }
        other => other,
    }
}

fn nft_failure(output: &CommandOutput) -> DomainError {
    let detail = output.stderr.trim();
    let detail = if detail.is_empty() {
        format!("exit status {}", output.status)
    } else {
        detail.to_owned()
    };
    DomainError::unavailable(format!("node firewall (nft: {detail})"))
}

fn table_missing(output: &CommandOutput) -> bool {
    let stderr = output.stderr.to_ascii_lowercase();
    stderr.contains("no such file or directory") || stderr.contains("does not exist")
}

#[async_trait]
impl InstanceFirewallProvider for NftFirewallManager {
    async fn apply_rules(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        self.mutate(|state, _| state.set_rules(target, rules)).await
    }

    async fn bypass(&self, provider_id: &str) -> Result<(), DomainError> {
        self.mutate(|state, _| state.bypass(provider_id)).await
    }

    async fn state(&self, provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        let mut guard = self.state.lock().await;
        let now = self.now_ms();
        let mut next = guard.clone();
        if next.prune_expired(now) {
            self.apply_state(&next).await?;
            self.save(&next)?;
            *guard = next;
        }
        guard
            .instances
            .get(provider_id)
            .map(crate::state::InstanceEntry::to_state)
            .ok_or_else(|| DomainError::not_found("instance firewall"))
    }

    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.mutate(|state, now| state.add_mapping(provider_id, request, now))
            .await
    }

    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        self.mutate(|state, _| state.remove_mapping(provider_id, protocol, public_port))
            .await
    }

    async fn remove_instance(&self, provider_id: &str) -> Result<(), DomainError> {
        self.mutate(|state, _| {
            state.remove_instance(provider_id);
            Ok(())
        })
        .await
    }

    async fn find_instance(
        &self,
        private_ip: std::net::Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        let mut guard = self.state.lock().await;
        let now = self.now_ms();
        let mut next = guard.clone();
        if next.prune_expired(now) {
            self.apply_state(&next).await?;
            self.save(&next)?;
            *guard = next;
        }
        Ok(guard
            .instance_for_private_address(private_ip)
            .map(crate::state::InstanceEntry::to_state))
    }
}

/// Expose the table name for diagnostics and tests.
#[must_use]
pub fn table_name() -> &'static str {
    TABLE
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    use agent_core::kind::InstanceKind;
    use leaf_kernel::fakes::FixedClock;

    #[derive(Default)]
    struct FakeNft {
        calls: StdMutex<Vec<(Vec<String>, Option<String>)>>,
        snapshot: StdMutex<String>,
        fail_apply: StdMutex<Option<String>>,
        fail_verify: StdMutex<bool>,
        missing: StdMutex<bool>,
    }

    impl FakeNft {
        fn calls(&self) -> Vec<(Vec<String>, Option<String>)> {
            self.calls.lock().expect("not poisoned").clone()
        }

        fn with_snapshot(self, snapshot: &str) -> Self {
            *self.snapshot.lock().expect("not poisoned") = snapshot.to_owned();
            self
        }

        fn failing_apply(self, message: &str) -> Self {
            *self.fail_apply.lock().expect("not poisoned") = Some(message.to_owned());
            self
        }

        fn failing_verify(self) -> Self {
            *self.fail_verify.lock().expect("not poisoned") = true;
            self
        }

        fn missing(self) -> Self {
            *self.missing.lock().expect("not poisoned") = true;
            self
        }
    }

    #[async_trait]
    impl CommandRunner for FakeNft {
        async fn run(
            &self,
            program: &str,
            args: &[String],
            stdin: Option<String>,
        ) -> Result<CommandOutput, DomainError> {
            assert_eq!(program, "nft");
            self.calls
                .lock()
                .expect("not poisoned")
                .push((args.to_vec(), stdin));
            if *self.missing.lock().expect("not poisoned") {
                return Ok(CommandOutput {
                    status: 1,
                    stdout: String::new(),
                    stderr: "Could not process rule: Operation not permitted".to_owned(),
                });
            }
            if args == strings(&APPLY_ARGS) {
                if let Some(message) = self.fail_apply.lock().expect("not poisoned").clone() {
                    return Ok(CommandOutput {
                        status: 1,
                        stdout: String::new(),
                        stderr: message,
                    });
                }
                return Ok(CommandOutput {
                    status: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if args == strings(&LIST_ARGS) {
                if *self.fail_verify.lock().expect("not poisoned")
                    && self
                        .calls
                        .lock()
                        .expect("not poisoned")
                        .iter()
                        .filter(|(args, _)| args == &strings(&LIST_ARGS))
                        .count()
                        > 1
                {
                    return Ok(CommandOutput {
                        status: 1,
                        stdout: String::new(),
                        stderr: "verify failed".to_owned(),
                    });
                }
                return Ok(CommandOutput {
                    status: 0,
                    stdout: self.snapshot.lock().expect("not poisoned").clone(),
                    stderr: String::new(),
                });
            }
            Ok(CommandOutput {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn clock() -> Arc<FixedClock> {
        Arc::new(FixedClock::new(
            "2026-12-20T10:00:00Z".parse().expect("a timestamp"),
        ))
    }

    fn rule(action: &str, protocol: &str, ports: &str) -> FirewallRuleSpec {
        FirewallRuleSpec {
            action: action.to_owned(),
            protocol: protocol.to_owned(),
            source: "0.0.0.0/0".to_owned(),
            destination: "0.0.0.0/0".to_owned(),
            ports: ports.to_owned(),
        }
    }

    fn target(
        provider_id: &str,
        kind: InstanceKind,
        public_ip: std::net::Ipv4Addr,
    ) -> InstanceFirewallTarget {
        InstanceFirewallTarget {
            provider_id: provider_id.to_owned(),
            kind,
            public_ip: Some(public_ip),
            public_ipv6: None,
            public_ipv6_prefix: None,
        }
    }

    #[tokio::test]
    async fn applying_rules_runs_nft_and_persists_state() {
        let fake = Arc::new(FakeNft::default());
        let path = std::env::temp_dir().join(format!("leaf-firewall-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let manager = NftFirewallManager::new(fake.clone(), clock()).with_state_path(&path);
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );
        manager
            .apply_rules(&vm, &[rule("allow", "tcp", "3389")])
            .await
            .expect("rules apply");

        let calls = fake.calls();
        assert!(calls.iter().any(|(args, stdin)| {
            args == &strings(&APPLY_ARGS)
                && stdin.as_deref().is_some_and(|script| {
                    script.contains("ip daddr 203.0.113.10")
                        && script.contains("dnat ip to")
                        && script.contains("snat ip to 203.0.113.10")
                })
        }));
        let saved = NftFirewallManager::load_state(&path).expect("persisted state");
        assert_eq!(saved.instances.len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn bypass_and_dynamic_mapping_round_trip() {
        let fake = Arc::new(FakeNft::default());
        let manager = NftFirewallManager::new(fake, clock());
        let game = target(
            "game-1",
            InstanceKind::Game,
            std::net::Ipv4Addr::new(203, 0, 113, 20),
        );
        manager.apply_rules(&game, &[]).await.expect("entry");
        let mapping = manager
            .add_mapping(
                "game-1",
                &DynamicMappingRequest {
                    protocol: "tcp".to_owned(),
                    public_port: 25565,
                    private_port: 25565,
                    ttl_seconds: 60,
                    description: "minecraft".to_owned(),
                },
            )
            .await
            .expect("mapping");
        assert_eq!(mapping.public_port, 25565);
        let state = manager.state("game-1").await.expect("state");
        assert!(state.enabled);
        assert_eq!(state.mappings.len(), 1);
        manager
            .remove_mapping("game-1", "tcp", 25565)
            .await
            .expect("removed");
        manager.bypass("game-1").await.expect("bypass");
        let state = manager.state("game-1").await.expect("state");
        assert!(!state.enabled);
        assert_eq!(state.rules, Vec::new());
    }

    #[tokio::test]
    async fn failed_apply_restores_the_previous_table() {
        let fake = Arc::new(
            FakeNft::default()
                .with_snapshot("table inet leaf { /* old */ }\n")
                .failing_apply("syntax error"),
        );
        let manager = NftFirewallManager::new(fake.clone(), clock());
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );
        let error = manager
            .apply_rules(&vm, &[rule("allow", "tcp", "3389")])
            .await
            .expect_err("apply fails");
        assert!(error.to_string().contains("syntax error"), "{error}");
        let calls = fake.calls();
        let restore = calls
            .iter()
            .filter(|(args, stdin)| {
                args == &strings(&APPLY_ARGS)
                    && stdin
                        .as_deref()
                        .is_some_and(|script| script.contains("/* old */"))
            })
            .count();
        assert_eq!(restore, 1);
    }

    #[tokio::test]
    async fn failed_verify_rolls_back() {
        let fake = Arc::new(
            FakeNft::default()
                .with_snapshot("table inet leaf { /* old */ }\n")
                .failing_verify(),
        );
        let manager = NftFirewallManager::new(fake.clone(), clock());
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );
        let error = manager
            .apply_rules(&vm, &[rule("allow", "tcp", "3389")])
            .await
            .expect_err("verify fails");
        assert!(error.to_string().contains("verify failed"), "{error}");
        assert!(fake.calls().iter().any(|(_, stdin)| {
            stdin
                .as_deref()
                .is_some_and(|script| script.contains("/* old */"))
        }));
    }

    #[tokio::test]
    async fn missing_or_unusable_nft_is_unavailable() {
        let fake = Arc::new(FakeNft::default().missing());
        let manager = NftFirewallManager::new(fake, clock());
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );
        let error = manager
            .apply_rules(&vm, &[rule("allow", "tcp", "3389")])
            .await
            .expect_err("nft unavailable");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
        assert!(
            error.to_string().contains("Operation not permitted"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn concurrent_mutations_are_serialized() {
        let fake = Arc::new(FakeNft::default());
        let manager = Arc::new(NftFirewallManager::new(fake.clone(), clock()));
        let first = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );
        let second = target(
            "vm-2",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 11),
        );
        let left = Arc::clone(&manager);
        let right = Arc::clone(&manager);
        let left_rules = [rule("allow", "tcp", "3389")];
        let right_rules = [rule("allow", "tcp", "22")];
        let (a, b) = tokio::join!(
            left.apply_rules(&first, &left_rules),
            right.apply_rules(&second, &right_rules)
        );
        a.expect("first");
        b.expect("second");
        let scripts: Vec<String> = fake
            .calls()
            .into_iter()
            .filter_map(|(args, stdin)| (args == strings(&APPLY_ARGS)).then_some(stdin).flatten())
            .collect();
        assert!(scripts.len() >= 2);
        assert!(
            scripts
                .last()
                .is_some_and(|script| script.contains("203.0.113.11"))
        );
    }

    fn config_snapshot(revision: u64, uplink: &str) -> node_config::ConfigSnapshot {
        use node_config::{
            BootstrapConfig, ConfigSnapshot, DesiredConfig, FeaturesConfig, FirewallConfig,
            FirewallToggles, UpnpConfig,
        };

        let desired = DesiredConfig::new(
            revision,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            FirewallConfig::new(uplink, true, FirewallToggles::new(true, true))
                .expect("valid firewall"),
            FeaturesConfig::new(UpnpConfig::new(false, 0).expect("valid upnp")),
        )
        .expect("valid desired");
        ConfigSnapshot::from_bootstrap(BootstrapConfig::default()).with_desired(desired)
    }

    fn last_apply_script(fake: &FakeNft) -> String {
        fake.calls()
            .into_iter()
            .filter(|(args, _)| args == &strings(&APPLY_ARGS))
            .filter_map(|(_, stdin)| stdin)
            .next_back()
            .expect("an applied nft script")
    }

    #[tokio::test]
    async fn uplink_follows_the_config_handle_on_apply_and_reapply() {
        let fake = Arc::new(FakeNft::default());
        let handle = node_config::ConfigHandle::new(config_snapshot(1, "eth0"));
        let manager = NftFirewallManager::new(fake.clone(), clock()).with_config(handle.clone());
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            std::net::Ipv4Addr::new(203, 0, 113, 10),
        );

        manager
            .apply_rules(&vm, &[rule("allow", "tcp", "3389")])
            .await
            .expect("rules apply");
        assert!(last_apply_script(&fake).contains("oifname \"eth0\" snat ip to"));
        assert_eq!(manager.uplink().await, "eth0");

        assert!(handle.replace(config_snapshot(2, "ens3")));
        assert_eq!(manager.uplink().await, "ens3");
        manager
            .reapply()
            .await
            .expect("reapply uses the new uplink");
        assert!(last_apply_script(&fake).contains("oifname \"ens3\" snat ip to"));

        assert!(handle.replace(config_snapshot(3, "enp0s3")));
        manager
            .apply_rules(&vm, &[rule("allow", "tcp", "22")])
            .await
            .expect("rules apply with the new uplink");
        assert!(last_apply_script(&fake).contains("oifname \"enp0s3\" snat ip to"));
    }
}
