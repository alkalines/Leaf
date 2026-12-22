# Proposal

## Why

The panel reaches each node through a ninety-RPC gRPC service while the node container is wired by hand: a static Wings `config.yml` baked into `docker/node-entrypoint.sh`, Incus networks, profiles and storage pools created outside the panel, a single hardcoded `leaf` pool for every instance disk, and a status view that is one node-level reading plus an on-demand instance state read. Console and file bytes also cross the panel, so a browser in one region talking to a node in another pays the round trip twice. The panel therefore cannot see what a node actually holds, cannot manage Incus or Wings configuration or storage, and a node install depends on hand-edited files.

## What Changes

- **BREAKING** One control channel: the panel talks to a node through a single HTTP/JSON action endpoint served by the node agent stack, where a request is `{"action": "wings.create_server", "data": {...}}` and the answer is JSON, replacing the `agent.v1.NodeAgent` gRPC service. The channel stays mutual-TLS only and panel-only.
- **BREAKING** Heavy traffic goes direct to the node: the agent serves a second, browser-facing data port that carries console text, VNC, and file downloads and uploads, configured by a public base URL and a TLS mode (its own certificate, or a terminator or tunnel in front with the agent on loopback). The panel authorizes the user and hands out a short-lived, single-use ticket scoped to one instance and one action; the browser connects to the node's public data URL with that ticket, so the bytes never cross the panel. SFTP stays Wings' own listener.
- Direct first, panel relay as fallback: when the browser cannot reach the node's data URL (ISP routing, blocked ports), the panel's console and signed file routes relay to the node over the panel's mTLS certificate, selected by a per-node policy (`fallback`, `always`, or `never`). Relay costs the panel the bytes, so it is a failure path. SFTP has no relay in this change; a user who cannot reach it uses the panel file manager or a tunnel hostname.
- Long-running actions return an operation handle; progress and the outcome are read from that handle, and the panel keeps streaming provisioning progress to the browser from it.
- The node agent owns Wings and Incus: it renders Wings' configuration, starts and restarts Wings, and applies Incus networks, profiles and storage pools from the desired configuration the panel pushes. No hand-edited `config.yml` on a node.
- Storage locations: a node declares the host directories it allows (its allowed parents); the panel defines named locations — a directory location inside a parent for game data, backups, archives, or an Incus `dir` pool, or a block location (a ZFS dataset, LVM volume group, or Ceph pool) for instance disks — and the agent creates and reconciles them while the snapshot reports each one's capacity and usage. A server's disk or data folder is placed on a chosen location, and the panel picks the location by free space or by an administrator's choice.
- Per-instance placement: a VM or container root disk goes on the chosen Incus pool instead of the hardcoded `leaf` pool, and a game server's data directory is placed on the chosen location by a symlink the agent creates before Wings starts the server.
- Mount safety without editing compose per path: the node container mounts the host root once at `/host` with shared propagation and the agent makes each allowed parent resolve at its host absolute path inside the container; every capability except the two the firewall needs is dropped; the agent refuses a directory location outside the declared parents; an instance only ever sees its own subdirectory of a location.
- Loopback-only internals: Wings and Incus listen on loopback and are reached by the agent alone. The panel never dials Incus or Wings directly, and no Incus port is published for the panel.
- One periodic status snapshot: the panel reads the node's full report every few seconds — resource readings, every instance with its state, uptime and network counters, storage pools and locations with capacity, firewall state with dynamic mappings, and Wings and Incus health. The worker heartbeat and the on-demand instance state read collapse into this snapshot.
- Firewall ownership stays in the agent, and the node firewall owns every instance's public address and public ports — game containers included: game containers stop publishing ports through Docker and their allocation ports are forwarded through the node firewall like an Incus instance. The agent reports the firewall's state, forwarded ports and dynamic mappings in the snapshot; the panel sends desired rules and reads back what the node applied.
- Incus storage pools become panel-managed through actions (list, create, update, delete, with the pool's driver and source), and a node reports each pool's inventory, configuration and usage.
- The node holds no client data: its instance records carry the provider id, kind, resources, image, network addresses and the runtime spec the instance needs to run, and no owner, user, billing or display metadata. SFTP login is answered by the panel.
- **BREAKING** The transport is replaced with no compatibility layer: an existing node must be reconfigured and its agent restarted on the new contract.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-protocol`: the panel/node contract becomes one HTTP/JSON action endpoint with a request envelope, a response envelope, operation handles, an error shape, and mTLS, replacing the gRPC service, its streams, reflection and health checking; the node also serves a data port whose tickets carry console, VNC and file bytes off the action endpoint.
- `node-runtime`: the agent configures and starts Wings and Incus itself, the node container starts only the agent, Incus and Wings listeners are loopback-only, the agent serves the data port and declares its allowed storage parents, and the node reports a full status snapshot.
- `nodes`: node liveness and readings come from the status snapshot, a node record carries the control endpoint instead of a gRPC port, a node carries its storage locations and a server carries its placement, the configuration document carries the desired node configuration the agent applies, and the admin node screen shows the reported instance states, storage locations and firewall state.
- `storage`: Incus storage pools are listed, created, updated and deleted through the node agent with their driver and source, a node reports each pool's configuration and usage, and an instance's disk or data directory is placed on a chosen location.
- `firewall`: the agent owns the node firewall end to end, the node firewall owns public ports for every instance kind including game containers (no Docker host port bindings), and the agent reports its state, forwarded ports and dynamic mappings in the status snapshot.
- `wings-shim`: the shim is fed from the instance spec the agent holds, and node-side records carry no client data.
- `dev-environment`: the node container starts only the agent, which starts Wings; the static Wings config template and the published Incus port are removed, the container mounts the host root once with shared propagation, and it drops unused capabilities.
- `console`: the console endpoint hands out the node's data URL and ticket when direct access is allowed, and keeps the panel relay as the fallback.
- `files`: signed download and upload URLs point at the node's data URL and ticket when direct access is allowed, and keep the panel relay as the fallback.

## Impact

- Shared contract: `backend/crates/proto` (`leaf-proto`) is replaced by a serde-based shared action contract crate used by both the node agent and the panel adapter.
- Node: `backend/crates/node/agent-grpc` is replaced by an HTTP server (actions, data port), `agent-core` gains a status snapshot port and a storage-location port, `provider-incus` gains pool management, per-instance pool selection and pool configuration reads, `provider-wings` and `wings-shim` drop client data from their records, and `backend/bins/agent` supervises Wings, serves both ports and creates data-root placements.
- Panel: `backend/crates/infra/agent-client`, `domain-nodes` (`NodeGateway`), `app-nodes` (heartbeat, locations), `app-servers` (provisioning, console, instance state, placement), `app-storage`, `http-nodes`, `http-servers`, `http-storage`, `bins/worker`, and a persistence migration for node endpoint fields, storage locations, placement, and the stored status snapshot.
- Frontend: the admin node detail screen shows reported instance states, storage locations, and firewall state; the console page connects to the node's data port with a ticket.
- Deployment: `docker-compose.yml` (storage-parent mounts, capability drop, data port), `docker/node-entrypoint.sh`, `docker/images.Dockerfile`, `justfile` node recipes, and `scripts/setup-host.sh`.
- Docs: `docs/agents/node.md`, `docs/agents/architecture.md`, `docs/agents/environment.md`, `docs/agents/rest-api.md`, and the `CLAUDE.md` boundary that names gRPC as the panel/node transport.
