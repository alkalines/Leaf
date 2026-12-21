//! Shared fakes and builders for the firewall executor tests.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use agent_core::kind::InstanceKind;
use async_trait::async_trait;
use firewall_executor::{
    DesiredInstance, DesiredMapping, DesiredRule, FirewallDesiredState, InstanceTargetSpec,
};
use leaf_kernel::clock::FixedClock;
use leaf_kernel::error::DomainError;
use nft_firewall::{CommandOutput, CommandRunner};

/// A command runner that records every nft invocation and can fail on demand.
#[derive(Default)]
pub struct FakeNft {
    calls: Mutex<Vec<(Vec<String>, Option<String>)>>,
    snapshot: Mutex<String>,
    fail_apply: Mutex<Option<String>>,
    unavailable: AtomicBool,
    yield_on_apply: AtomicBool,
    active_applies: AtomicUsize,
    max_active_applies: AtomicUsize,
}

impl FakeNft {
    #[must_use]
    pub fn with_snapshot(self, snapshot: &str) -> Self {
        {
            let mut guard = self.snapshot.lock().expect("not poisoned");
            snapshot.clone_into(&mut guard);
        }
        self
    }

    #[must_use]
    pub fn with_yield_on_apply(self) -> Self {
        self.yield_on_apply.store(true, Ordering::SeqCst);
        self
    }

    pub fn set_failing_apply(&self, message: Option<&str>) {
        *self.fail_apply.lock().expect("not poisoned") = message.map(str::to_owned);
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    #[must_use]
    pub fn calls(&self) -> Vec<(Vec<String>, Option<String>)> {
        self.calls.lock().expect("not poisoned").clone()
    }

    #[must_use]
    pub fn apply_scripts(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|(args, _)| is_apply(args))
            .filter_map(|(_, stdin)| stdin)
            .collect()
    }

    #[must_use]
    pub fn max_active_applies(&self) -> usize {
        self.max_active_applies.load(Ordering::SeqCst)
    }
}

fn is_apply(args: &[String]) -> bool {
    args.len() == 2 && args[0] == "-f" && args[1] == "-"
}

fn is_list(args: &[String]) -> bool {
    args.len() == 4
        && args[0] == "list"
        && args[1] == "table"
        && args[2] == "inet"
        && args[3] == "leaf"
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

        if self.unavailable.load(Ordering::SeqCst) {
            return Err(DomainError::unavailable("nft binary is missing"));
        }

        if is_apply(args) {
            let active = self.active_applies.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active_applies.fetch_max(active, Ordering::SeqCst);
            if self.yield_on_apply.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
            let failure = self.fail_apply.lock().expect("not poisoned").clone();
            self.active_applies.fetch_sub(1, Ordering::SeqCst);
            if let Some(message) = failure {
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

        if is_list(args) {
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

pub fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        "2026-12-20T10:00:00Z".parse().expect("a timestamp"),
    ))
}

pub fn desired(uplink: &str, instances: Vec<DesiredInstance>) -> FirewallDesiredState {
    FirewallDesiredState {
        uplink: uplink.to_owned(),
        instances,
    }
}

pub fn target(provider_id: &str, kind: InstanceKind, public_ip: Ipv4Addr) -> InstanceTargetSpec {
    InstanceTargetSpec {
        provider_id: provider_id.to_owned(),
        kind,
        public_ip: Some(public_ip),
        public_ipv6: None,
        public_ipv6_prefix: None,
    }
}

pub fn instance(target: InstanceTargetSpec, rules: Vec<DesiredRule>) -> DesiredInstance {
    DesiredInstance {
        target,
        bypass: false,
        rules,
        mappings: Vec::new(),
    }
}

pub fn rule(action: &str, protocol: &str, ports: &str) -> DesiredRule {
    DesiredRule {
        action: action.to_owned(),
        protocol: protocol.to_owned(),
        source: "0.0.0.0/0".to_owned(),
        destination: "0.0.0.0/0".to_owned(),
        ports: ports.to_owned(),
    }
}

pub fn mapping(
    protocol: &str,
    public_port: u16,
    private_port: u16,
    ttl_seconds: u32,
) -> DesiredMapping {
    DesiredMapping {
        protocol: protocol.to_owned(),
        public_port,
        private_port,
        ttl_seconds,
        description: "test mapping".to_owned(),
    }
}
