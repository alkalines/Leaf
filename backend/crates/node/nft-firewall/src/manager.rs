//! Serialized nftables apply/rollback manager implementing the node firewall port.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget,
};
use agent_core::network::FirewallRuleSpec;
use async_trait::async_trait;
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use tokio::sync::Mutex;

use crate::command::{CommandOutput, CommandRunner};
use crate::render::{TABLE, render, restore_script};
use crate::state::FirewallState;

/// The nftables table listing command.
const LIST_ARGS: [&str; 4] = ["list", "table", "inet", "leaf"];
/// The nftables apply command.
const APPLY_ARGS: [&str; 2] = ["-f", "-"];

/// The node firewall manager.
pub struct NftFirewallManager {
    state: Mutex<FirewallState>,
    runner: Arc<dyn CommandRunner>,
    clock: Arc<dyn Clock>,
    uplink: String,
    state_path: Option<PathBuf>,
}

impl NftFirewallManager {
    /// Build a manager over a command runner and clock.
    #[must_use]
    pub fn new(runner: Arc<dyn CommandRunner>, clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Mutex::new(FirewallState::new()),
            runner,
            clock,
            uplink: "eth0".to_owned(),
            state_path: None,
        }
    }

    /// Use `clock` and the host clock by default.
    #[must_use]
    pub fn system(runner: Arc<dyn CommandRunner>) -> Self {
        Self::new(runner, Arc::new(SystemClock))
    }

    /// Set the egress interface used for source NAT.
    #[must_use]
    pub fn with_uplink(mut self, uplink: impl Into<String>) -> Self {
        self.uplink = uplink.into();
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
        render(&state, &self.uplink)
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
        let script = render(state, &self.uplink)?;
        let snapshot = self.snapshot().await?;
        if let Err(error) = self.apply_script(&script).await {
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
            public_ports: Vec::new(),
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
}
