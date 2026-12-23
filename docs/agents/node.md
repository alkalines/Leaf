# Node: agent, Incus, Wings and the firewall

The panel talks to each node **only** through the agent's action endpoint, `POST /v1/actions` on port `7171`, over mutual TLS; the endpoint is panel-only and the node's control port is never exposed through the data port. Inside the node container the agent dispatches to providers, owns the node firewall, renders and supervises Wings, and serves the browser-facing data port:

```
agent (agent-http action endpoint, mTLS) → ProviderRegistry
   ├─ IncusProvider (Vm, Container) ──host unix socket──▶ Incus (host)
   ├─ WingsProvider (Game) ──HTTP/WS 127.0.0.1:8082──▶ Wings (fork, Go)
   ├─ MockProvider (dev and tests)
   └─ nft firewall (table inet leaf) ◀── nft -f - ──▶ host nftables
wings-shim (127.0.0.1:8081) ◀── "remote API" called by Wings
agent data port (7172) ◀── console, VNC, and file transfers with tickets
UPnP IGD (0.0.0.0:1900 SSDP, 0.0.0.0:8089 HTTP) ──▶ nft firewall
```

The node container runs only the agent; the agent renders `/etc/pelican/config.yml` from the node configuration the panel pushes and starts and supervises Wings as a child process, so both log to Docker. It mounts the host root once at `/host` with recursive slave propagation and reaches the host Incus and Docker sockets through it; it does not run an Incus daemon, QEMU, systemd, or a nested Docker daemon. The container drops every capability and adds back only `NET_ADMIN` and `NET_RAW`. See [`environment.md`](environment.md) for the host setup and container mounts.

## Node onboarding

A node starts from the `config.yml` the panel generates when an administrator creates the node. The file carries `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind`, and `system.pki_dir`; the agent reads it from `/etc/leaf/config.yml`, or `AGENT_CONFIG_PATH` / `--config` (the dev containers mount it at `/data/node-config.yml` or `/data/agent-config.yml`). The agent has no identity until that file exists.

On startup, the agent generates a key pair and CSR when it has no certificate, posts the CSR to the panel's enrollment route with `Authorization: Bearer <token_id>.<token>`, checks that the returned CA matches `ca_certificate`, writes `node.pem`, `node-key.pem`, and `ca.pem` under `system.pki_dir`, and serves its control endpoint over mTLS. It then fetches its desired node configuration with the same token and applies it; the panel still pushes `node.configure` on later node updates. Wings, the shim, activity reporting, and SFTP forwarding use the same token pair. Rotating the token invalidates the old one and requires saving the new `config.yml` on the node.

## Action endpoint

`agent-api` is the shared contract crate. A call posts `{"action": "<namespace>.<operation>", "data": {...}}` and receives `{"ok": true, "data": {...}}` or `{"ok": false, "error": {"code": "...", "message": "..."}}`; the error codes map to domain errors in `agent-client`. Namespaces are `node.*`, `instance.*`, `wings.*`, `incus.*`, `storage.*`, `firewall.*`, and `media.*`. Long-running actions (create, download, rebuild, clone, resize, migrate, transfer, install) answer an operation id at once and `node.operation` reads steps, progress, and the outcome, driving the streaming ports internally. `GET /readyz` is the readiness probe. The old gRPC service, streams, reflection, and health checking are gone.

The worker heartbeat reads `node.status` every few seconds: node readings, every reported instance with state, uptime and network counters (including unmanaged instances), pools and storage locations with capacity and usage, firewall state with dynamic mappings, and Wings and Incus health. `node.configure` carries the desired node configuration (data roots, allowed storage parents, storage locations, control and data endpoints, Incus pools, networks, profiles, and Wings settings); the agent creates what is missing, leaves what matches, creates the directory locations and data roots, and reports an Incus or path refusal with its reason. A failed push still saves the panel-side node change and reports the push failure.

## Data port, tickets, and relay

The agent serves a second, browser-reachable listener on port `7172` carrying console text, VNC, and file downloads and uploads: `GET /v1/console/{instance}`, `GET /v1/vnc/{instance}`, `GET /v1/files/{instance}/download`, and `POST /v1/files/{instance}/upload`. It never serves an action. In direct mode it serves TLS with the node's configured certificate and a public listen address; in external mode it binds loopback behind a terminator or tunnel (for example Cloudflare Tunnel) and the container publishes no port. The node's data endpoint carries the public base URL, optional per-purpose console and files URLs, the listen address, the TLS mode, and the relay policy.

The panel authorizes the caller, asks the node for a ticket (`instance.console_ticket` or `instance.file_ticket`), and answers the browser the node's data URL with the ticket attached instead of relaying bytes. The node mints and verifies the ticket itself with a node secret over the instance, the action, the file path where applicable, an expiry under a minute, and a single-use nonce; a ticket for another action, instance, or path, an expired or reused ticket, and a throttled series of failed attempts are refused. The ticket secret never leaves the node.

When the browser cannot reach the direct data URL, the panel's console WebSocket and signed file routes relay to the node's data port over the panel's client certificate; the data port accepts the panel certificate as an alternative to a browser ticket and refuses any other certificate. The node's relay policy chooses `fallback` (default: try direct once, then relay once without a prompt), `always` (relay only, no data URL offered), or `never` (direct only; a direct failure is a connection error and the panel does not relay). If both attempts fail, the page shows the connection error.

## Storage parents and locations

A node declares its allowed storage parents (host absolute directories such as `/data` or `/mnt`). For each parent the agent creates a container-local symlink `<parent> -> /host/<parent>`, so the host path is valid verbatim inside the container and a filesystem mounted under a declared parent appears without recreating the container. A directory storage location must sit inside an allowed parent: the agent canonicalizes it, refuses a path outside every parent or a symlink escaping one with a validation error, and creates and reconciles it. A block location (a ZFS dataset, LVM volume group, or Ceph pool used for instance disks) is a device-level name and is exempt from the parent rule. The snapshot reports each location's capacity and usage; the panel places a game server's data directory on a chosen location and a VM or container's root disk on a chosen Incus pool.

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

`MockProvider` simulates provisioning with progress, emits stats every 1s and echoes the console. It is the provider the mock dev stack's agent runs (`just agent-up` after saving `data/agent-config.yml`); `just dev` and `just dev-real` use the real-provider agent in the node container, which the panel reaches through the host gateway after the administrator creates the node and saves `data/node-config.yml`.

## Private networks and the node firewall

Every instance owns a fixed private `/24` derived from its kind and provider id (`agent-core::firewall::PrivateNetwork`): VMs `10.100.0.0/16`, Incus containers `10.101.0.0/16`, game containers `10.102.0.0/16`, gateway `.1`, instance `.2`. Every instance also owns a fixed private IPv6 `/64` derived from the same hash octet: VMs `fd64:<octet>::/64`, Incus containers `fd65:<octet>::/64`, game containers `fd66:<octet>::/64`, gateway `::1`, instance `::2`. The provider networks and the firewall manager derive the same values, so no private addressing crosses the panel/agent boundary. A collision is refused with a validation error.

`agent-core::firewall::InstanceFirewallProvider` is the host firewall port. `nft-firewall::NftFirewallManager` implements it: it validates rules, renders one `table inet leaf` script, snapshots the previous table, applies with `nft -f -`, verifies, restores on failure, serializes mutations, and persists state to a JSON file. DNAT forwards allowed public-address ports to the private address, SNAT makes egress report the public address, the forward chain enforces default-deny with deny-before-allow ordering, bypass mode accepts all traffic for the instance, and input drops new traffic to public addresses owned by instances. For IPv6, DNAT forwards an individual public `/128` to the private IPv6 address and SNAT makes egress report it; a delegated router `/64` is forwarded to the private IPv6 address while egress from the prefix is accepted without NAT so clients keep their public addresses, and the instance's own traffic SNATs to the router address. Rules match their address family, `any` applies to both families, and ICMP renders as `icmpv6` for IPv6. When `nft` is missing or unusable the manager returns an unavailable error and leaves other agent operations working.

Instances are isolated from each other and from host-local services. The forward chain drops traffic whose source and destination are both in the instance subnet set before any accept rule, so one VM cannot reach another VM's or container's private ports even when the destination firewall is bypassed. The input chain allows DHCP and DNS to each instance's own gateway and drops other new instance-to-host traffic, so private addresses and the gateway cannot be used to reach panel, Incus, Wings, or host management services. The same holds over IPv6: DHCPv6, DNS, and neighbor discovery to the instance's own gateway are allowed, other new instance-to-host IPv6 traffic is dropped, and new traffic to owned public IPv6 addresses or prefixes is dropped. Public-address traffic still follows each instance's allow rules or bypass mode.

Dynamic mappings are temporary DNAT/forward entries with a protocol, public port, private port, and expiry. `upnp-igd` serves SSDP discovery and the `GetExternalIPAddress`, `AddPortMapping`, and `DeletePortMapping` SOAP actions, resolves the source address to an instance, scopes mappings to that instance's public address, clamps leases, and removes expired entries. Mappings are refused while the instance firewall is bypassed.

## Incus (`provider-incus`)

- Connects to the host Incus daemon through the unix socket mounted at `/host/var/lib/incus/unix.socket` (the `INCUS_SOCKET` environment variable names it in the node container).
- The `incus-client` crate (generated from the official OpenAPI, still 0.1.x) stays encapsulated in the `IncusApi` struct: the rest of the crate only knows `IncusApi`, so swapping in a custom client is a local change.
- Creating an instance first creates a per-instance bridge network named `leaf-<hash>` with the derived IPv4 `/24`, gateway `.1`, a single-address DHCP range for `.2`, `ipv4.nat=false`, and the derived private IPv6 `/64` with `ipv6.nat=false`, stateful DHCPv6, and a single-address DHCPv6 range for `::2`, then attaches the instance's `eth0` to it. Deletion is idempotent: an instance already missing from Incus still removes its per-instance bridge network and its per-instance node firewall state, and a running instance is force-stopped first. The `instance.delete` action carries the instance kind (`vm`, `container`, or `game`; empty keeps the legacy provider-probe behavior) so the request resolves the right provider without guessing.
- Writes return an *operation*; wait with `/1.0/operations/{id}/wait` and forward progress to the `ProgressSink`.
- Incus console and exec are websockets (`tokio-tungstenite`).
- Rebuild stops a running instance first (Incus rebuilds only stopped instances), resolves the template name through the shared image source mapping (`images:`, `ubuntu:`, or a local alias), starts the instance again to set the root password through `chpasswd` with the entry on stdin, and leaves an originally stopped instance stopped; VM root password changes wait for the guest agent after boot.
- `ListOsImages` fetches the Linux Containers curated simplestreams catalog from `https://images.linuxcontainers.org/streams/v1/images.json` through the provider's URL fetcher, filters products to the node architecture (read from Incus `/1.0` environment, falling back to the build architecture), and maps each product's newest version to its alias, distribution, release, variant, architecture, and VM/container support for Local template auto-fill in the Operating Systems admin screen. Dynamic instance creation depends on the node reaching the same simplestreams remote.
- Media downloads carry `source_kind` (`url`, `file`, or `incus`). With `incus`, `provider-incus` pulls the alias from the simplestreams image server through an Incus image-source request (`POST /1.0/images` with `source.type=image`, `mode=pull`, `protocol=simplestreams`) and creates the image under the template name; `url` and `file` keep the existing download path. `all_nodes` templates download the image to every node at creation, while `dynamic` templates (Incus-only) are stored without node downloads and create instances from the `images:<alias>` remote image source, which `image_source` resolves to the simplestreams server so Incus pulls the image on demand.
- Instance stats come from `/1.0/instances/{name}/state`: CPU is the delta of `cpu.usage` nanoseconds over wall time (percentage of one core), memory and disk come from the instance's own usage, network sums non-loopback interface counters, and the memory limit is parsed from the instance's `limits.memory` config. Wings reports each game server's own CPU, memory, and network from its server API and measures the server's data directory for disk usage, because Wings' `disk_bytes` only tracks writes made through its file manager.

## Wings (`provider-wings` + `wings-shim`)

- Wings runs in the node container against the host Docker socket. Its API listens on `127.0.0.1:8082`; `WingsClient` wraps its HTTP/WS calls, with endpoint and token coming from the agent config (the default `wings_url` is `http://127.0.0.1:8082`).
- Wings fetches the server configuration and reports states by calling the panel (`remote` package in the Go code). What answers in the panel's place is `wings-shim`, using the data the agent received over the control endpoint and the action server. The fork points the "remote" at the shim. The shim forwards Wings' SFTP authentication (`POST /api/remote/sftp/auth`) to the panel's `/api/remote/sftp/auth` with the node credential and returns the panel's answer; the node holds no SFTP accounts, passwords, or SSH keys.
- The provider persists each server's spec and shim record in `.leaf-servers.json` under the data directory and reloads it when the agent starts, publishing every record to the shim before Wings fetches its list. Without this file an agent restart leaves Wings unable to sync a server it still knows, and a node reboot leaves Wings with no servers to load.
- Configuration updates carry the same provider extras as creation (`name`, install script, invocation, environment, process configuration, primary address) and restore an unknown game server from the update, so a server whose state file was lost can be recovered by the panel's next configuration push. The worker pushes a game server's configuration before every power action.
- The endpoints the `remote` package calls, with the expected fields, are documented in `crates/node/wings-shim/ENDPOINTS.md`. That file is the shim's source of truth; update it together with the code.
- Game containers enable `force_outgoing_ip` and run on a Docker bridge named `ip-<allocation-ip>`. Before creating the server, `WingsProvider` ensures that bridge exists with the derived fixed IPv4 and IPv6 subnets and gateways through the Docker CLI (`provider-wings::network`), so the container keeps the private `.2` addresses. Deleting the server removes the bridge after Wings removes the container.
- The node firewall owns every game container's public ports: the provider and the shim record set `allocations.firewall_owned_ports`, and the Wings fork then skips Docker host port bindings and drops Docker's `com.docker.network.host_ipv4` source NAT while keeping the container on its private bridge and exposing the allocation ports. The allocation ports are forwarded by the node firewall from the instance's public address to its private address; an existing container that still publishes host ports is reported as needing a recreate and recreated through Wings before forwarding applies.
- `AGENT_PROVIDER=real` registers both real providers, starts the shim in the same process, and attaches the node firewall manager. The node container's entrypoint starts only the agent; the agent starts and supervises Wings, so `just node-up` is all that is needed; `just agent-real` reports whether the agent is listening and `just node-wings` follows the node logs.

Incus instances carry the `leaf-` prefix, so a node's own instances are never mistaken for the panel's. A create without an id in the spec's extras mints one and the panel adopts what the provider reports.

### The integration run

`just dev-real` starts Postgres and the panel unconfigured. Create a node in the panel, save its `config.yml` to `data/node-config.yml`, then run `just node-up`; the node container's agent enrolls, fetches its configuration, and supervises Wings. The log lines to look for in `docker compose logs node` are `fetching list of servers from API`, `processing servers returned by the API total_configs=1` and `finished loading configuration server=<uuid>`. For a run without the panel, `cargo test -p wings-shim --test serve -- --ignored --nocapture` inside the node serves the same contract with one game server.
