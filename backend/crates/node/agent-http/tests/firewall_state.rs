mod common;

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use agent_api::{ErrorCode, StatusSnapshot};
use agent_core::InstanceState;
use agent_core::firewall::{
    DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallTarget, PublicPort,
};
use agent_core::kind::InstanceKind;
use agent_core::network::FirewallRuleSpec;
use agent_core::status::{InstanceSnapshot, ProviderStatus, ServiceHealth, StatusProvider};
use agent_http::ActionServer;
use async_trait::async_trait;
use leaf_kernel::clock::FixedClock;
use leaf_kernel::error::DomainError;
use nft_firewall::{CommandOutput, CommandRunner, NftFirewallManager};
use serde_json::json;

#[derive(Default)]
struct FakeNft {
    calls: Mutex<Vec<(Vec<String>, Option<String>)>>,
    missing: AtomicBool,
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
        if self.missing.load(Ordering::SeqCst) {
            return Ok(CommandOutput {
                status: 1,
                stdout: String::new(),
                stderr: "Could not process rule: Operation not permitted".to_owned(),
            });
        }
        Ok(CommandOutput {
            status: 0,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

struct FixedStatus {
    status: ProviderStatus,
}

#[async_trait]
impl StatusProvider for FixedStatus {
    fn supports_status(&self) -> bool {
        true
    }

    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        Ok(self.status.clone())
    }
}

fn status_provider() -> Arc<dyn StatusProvider> {
    Arc::new(FixedStatus {
        status: ProviderStatus {
            service: ServiceHealth {
                service: "incus".to_owned(),
                healthy: true,
                version: None,
                error: None,
            },
            instances: vec![InstanceSnapshot {
                provider_id: "outside-1".to_owned(),
                kind: InstanceKind::Container,
                state: InstanceState::Running,
                uptime_seconds: 10,
                rx_bytes: 0,
                tx_bytes: 0,
                cpu_percent: None,
                memory_used_mb: None,
                memory_limit_mb: None,
                disk_used_bytes: None,
            }],
            ..ProviderStatus::default()
        },
    })
}

fn target() -> InstanceFirewallTarget {
    InstanceFirewallTarget {
        provider_id: "outside-1".to_owned(),
        kind: InstanceKind::Container,
        public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
        public_ipv6: None,
        public_ipv6_prefix: None,
        public_ports: vec![PublicPort {
            protocol: "tcp".to_owned(),
            port: 25565,
        }],
    }
}

fn rules() -> Vec<FirewallRuleSpec> {
    vec![FirewallRuleSpec {
        action: "allow".to_owned(),
        protocol: "tcp".to_owned(),
        source: "0.0.0.0/0".to_owned(),
        destination: "0.0.0.0/0".to_owned(),
        ports: "22".to_owned(),
    }]
}

async fn snapshot(server: &Arc<ActionServer>) -> StatusSnapshot {
    let answer = common::call_action(server, "node.status", json!({})).await;
    let data = answer.into_result().expect("a snapshot");
    serde_json::from_value(data).expect("a status snapshot")
}

fn server_with(firewall: Arc<NftFirewallManager>) -> Arc<ActionServer> {
    Arc::new(
        ActionServer::new(
            common::mock_registry(),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_status_provider(status_provider())
        .with_firewall(firewall),
    )
}

#[tokio::test]
async fn an_expired_mapping_disappears_from_the_next_snapshot() {
    let clock = Arc::new(FixedClock::new(
        "2026-12-22T10:00:00Z".parse().expect("a timestamp"),
    ));
    let runner = Arc::new(FakeNft::default());
    let firewall = Arc::new(NftFirewallManager::new(runner.clone(), clock.clone()));
    firewall
        .apply_rules(&target(), &rules())
        .await
        .expect("the firewall applies");
    firewall
        .add_mapping(
            "outside-1",
            &DynamicMappingRequest {
                protocol: "tcp".to_owned(),
                public_port: 25566,
                private_port: 25566,
                ttl_seconds: 1,
                description: "temporary".to_owned(),
            },
        )
        .await
        .expect("the mapping is added");
    let server = server_with(firewall);
    let before = snapshot(&server).await;
    assert_eq!(before.firewall.instances[0].mappings.len(), 1);
    assert_eq!(before.firewall.instances[0].mappings[0].public_port, 25566);

    clock.advance(2);
    let after = snapshot(&server).await;

    assert!(after.firewall.available, "{:?}", after.firewall.error);
    let state = &after.firewall.instances[0];
    assert!(state.mappings.is_empty(), "{state:?}");
    assert_eq!(state.public_ip.as_deref(), Some("203.0.113.10"));
    assert_eq!(state.public_ports[0].port, 25565);
    assert_eq!(state.rules[0].ports, "22");
    assert_eq!(after.instances[0].public_ports[0].port, 25565);
    let applied = runner.calls.lock().expect("not poisoned");
    let last_apply = applied
        .iter()
        .rev()
        .find(|(args, _)| args == &["-f", "-"])
        .and_then(|(_, stdin)| stdin.clone())
        .expect("an apply script");
    assert!(
        !last_apply.contains("25566"),
        "the expired mapping is still rendered: {last_apply}"
    );
}

#[tokio::test]
async fn an_unavailable_nft_is_reported_with_its_reason_in_the_snapshot() {
    let clock = Arc::new(FixedClock::new(
        "2026-12-22T10:00:00Z".parse().expect("a timestamp"),
    ));
    let runner = Arc::new(FakeNft::default());
    let firewall = Arc::new(NftFirewallManager::new(runner.clone(), clock.clone()));
    firewall
        .apply_rules(&target(), &rules())
        .await
        .expect("the firewall applies");
    firewall
        .add_mapping(
            "outside-1",
            &DynamicMappingRequest {
                protocol: "tcp".to_owned(),
                public_port: 25566,
                private_port: 25566,
                ttl_seconds: 1,
                description: "temporary".to_owned(),
            },
        )
        .await
        .expect("the mapping is added");
    clock.advance(2);
    runner.missing.store(true, Ordering::SeqCst);
    let server = server_with(firewall);

    let snapshot = snapshot(&server).await;

    assert!(!snapshot.firewall.available);
    let error = snapshot.firewall.error.expect("the firewall reason");
    assert_eq!(error.code(), ErrorCode::Unavailable);
    assert!(error.message().contains("nft"), "{error:?}");
    assert_eq!(snapshot.instances.len(), 1);
}
