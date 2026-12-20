# Node: agent, Incus and Wings

The panel talks to each node **only** through the `agent.v1.NodeAgent` gRPC service, with mTLS. Inside the node, the agent dispatches to providers:

```
agent (tonic) → ProviderRegistry
   ├─ IncusProvider (Vm, Container) ──unix socket──▶ Incus
   ├─ WingsProvider (Game) ──HTTP/WS 127.0.0.1──▶ Wings (fork, Go)
   └─ MockProvider (dev and tests)
wings-shim (127.0.0.1) ◀── "remote API" called by Wings
```

## `InstanceProvider` port (`agent-core`)

```rust
#[async_trait]
pub trait InstanceProvider: Send + Sync {
    fn kinds(&self) -> &[InstanceKind];
    async fn create(&self, spec: InstanceSpec, progress: ProgressSink) -> Result<ExternalId>;
    async fn delete(&self, id: &ExternalId) -> Result<()>;
    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<()>;
    async fn status(&self, id: &ExternalId) -> Result<InstanceState>;
    async fn stats(&self, id: &ExternalId) -> Result<BoxStream<'static, InstanceStats>>;
    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession>;
}
```

`MockProvider` simulates provisioning with progress, emits stats every 1s and echoes the console. It is the provider the dev stack's agent runs (`just dev-up`).

## Incus (`provider-incus`)

- Connects through the unix socket (`/var/lib/incus/unix.socket`, configurable).
- The `incus-client` crate (generated from the official OpenAPI, still 0.1.x) stays encapsulated in the `IncusApi` struct: the rest of the crate only knows `IncusApi`, so swapping in a custom client is a local change.
- Writes return an *operation*; wait with `/1.0/operations/{id}/wait` and forward progress to the `ProgressSink`.
- Incus console and exec are websockets (`tokio-tungstenite`).
- Instance stats come from `/1.0/instances/{name}/state`: CPU is the delta of `cpu.usage` nanoseconds over wall time (percentage of one core), memory and disk come from the instance's own usage, network sums non-loopback interface counters, and the memory limit is parsed from the instance's `limits.memory` config. Wings reports each game server's own CPU, memory, and network from its server API and measures the server's data directory for disk usage, because Wings' `disk_bytes` only tracks writes made through its file manager.

## Wings (`provider-wings` + `wings-shim`)

- The Wings fork listens on `127.0.0.1`. `WingsClient` wraps its HTTP/WS calls, with endpoint and token coming from the agent config.
- Wings fetches the server configuration and reports states by calling the panel (`remote` package in the Go code). What answers in the panel's place is `wings-shim`, using the data the agent received over gRPC. The fork points the "remote" at the shim.
- The provider persists each server's spec and shim record in `.leaf-servers.json` under the data directory and reloads it when the agent starts, publishing every record to the shim before Wings fetches its list. Without this file an agent restart leaves Wings unable to sync a server it still knows, and a node reboot leaves Wings with no servers to load.
- Configuration updates carry the same provider extras as creation (`name`, install script, invocation, environment, process configuration, primary address) and restore an unknown game server from the update, so a server whose state file was lost can be recovered by the panel's next configuration push. The worker pushes a game server's configuration before every power action.
- The endpoints the `remote` package calls, with the expected fields, are documented in `crates/node/wings-shim/ENDPOINTS.md`. That file is the shim's source of truth; update it together with the code.

`AGENT_PROVIDER=real` (`just agent-real`) registers both real providers and
starts the shim in the same process. Its settings come from `AgentConfig`:
`wings_url` is where the fork listens, `shim_bind` where the shim answers (which
`remote:` in `/etc/pelican/config.yml` must point at), and `wings_token_id` /
`wings_token` are the pair Wings sends.

Incus instances carry the `leaf-` prefix, so a node's own instances are never
mistaken for the panel's. A create without an id in the spec's extras mints one
and the panel adopts what the provider reports.

### The integration run

`just agent-real` runs inside the node container and starts the shim inside the agent; for a run without the panel, `cargo test -p wings-shim --test serve -- --ignored --nocapture` inside the node serves the same contract with one game server. With either listening on `127.0.0.1:8081`, `just node-wings` boots the fork, which fetches that server, resets its state and loads its configuration. The log lines to look for are `fetching list of servers from API`, `processing servers returned by the API total_configs=1` and `finished loading configuration server=<uuid>`.

## Incus + Docker on the same host

Wings uses Docker, and Docker changes the firewall's FORWARD policy, which can cut the network of Incus instances. The configuration that fixes this lives in [`docs/agents/environment.md`](environment.md#incus-and-docker-on-one-host), with a manual connectivity test.

