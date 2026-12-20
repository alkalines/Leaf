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

`MockProvider` simulates provisioning with progress, emits stats every 1s and echoes the console. It is the provider the mock dev stack's agent runs (`just dev-up`); `just dev` and `just dev-real` use the real-provider agent in the node container, which the panel reaches as `node-1:7171`.

## Incus (`provider-incus`)

- Connects through the unix socket (`/var/lib/incus/unix.socket`, configurable).
- The `incus-client` crate (generated from the official OpenAPI, still 0.1.x) stays encapsulated in the `IncusApi` struct: the rest of the crate only knows `IncusApi`, so swapping in a custom client is a local change.
- Writes return an *operation*; wait with `/1.0/operations/{id}/wait` and forward progress to the `ProgressSink`.
- Incus console and exec are websockets (`tokio-tungstenite`).
- Rebuild stops a running instance first (Incus rebuilds only stopped instances), resolves the template name through the shared image source mapping (`images:`, `ubuntu:`, or a local alias), starts the instance again to set the root password through `chpasswd` with the entry on stdin, and leaves an originally stopped instance stopped; VM root password changes wait for the guest agent after boot.

## Wings (`provider-wings` + `wings-shim`)

- The Wings fork listens on `127.0.0.1`. `WingsClient` wraps its HTTP/WS calls, with endpoint and token coming from the agent config.
- Wings fetches the server configuration and reports states by calling the panel (`remote` package in the Go code). What answers in the panel's place is `wings-shim`, using the data the agent received over gRPC. The fork points the "remote" at the shim.
- The endpoints the `remote` package calls, with the expected fields, are documented in `crates/node/wings-shim/ENDPOINTS.md`. That file is the shim's source of truth; update it together with the code.

`AGENT_PROVIDER=real` (`just agent-real`, or the background agent `just dev-real` starts in the node container) registers both real providers and starts the shim in the same process. Its settings come from `AgentConfig`: `wings_url` is where the fork listens, `shim_bind` where the shim answers (which `remote:` in `/etc/pelican/config.yml` must point at), and `wings_token_id` / `wings_token` are the pair Wings sends. The node container's own Incus is separate from any host Incus daemon; `just node-webui` adds it as the host's `leaf-node` remote and prints how to open its WebUI with `incus webui leaf-node:`.

Incus instances carry the `leaf-` prefix, so a node's own instances are never
mistaken for the panel's. A create without an id in the spec's extras mints one
and the panel adopts what the provider reports.

### The integration run

`just agent-real` runs inside the node container and starts the shim inside the agent; for a run without the panel, `cargo test -p wings-shim --test serve -- --ignored --nocapture` inside the node serves the same contract with one game server. With either listening on `127.0.0.1:8081`, `just node-wings` boots the fork, which fetches that server, resets its state and loads its configuration. The log lines to look for are `fetching list of servers from API`, `processing servers returned by the API total_configs=1` and `finished loading configuration server=<uuid>`.

## Incus + Docker on the same host

Wings uses Docker, and Docker changes the firewall's FORWARD policy, which can cut the network of Incus instances. The configuration that fixes this lives in [`docs/agents/environment.md`](environment.md#incus-and-docker-on-one-host), with a manual connectivity test.

