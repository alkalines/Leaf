# Node: agent, executors, Incus, Wings and the firewall

The panel talks to each node **only** through the `agent.v1.NodeAgent` gRPC service on port 7171. The channel is TLS 1.3 with the hybrid `X25519MLKEM768` group and mutual certificates, and every message body carries the versioned post-quantum envelope. Inside the node an unprivileged agent owns the runtime port, and narrow executors own host authority over private Unix-socket IPC:

```
panel ── TLS 1.3 X25519MLKEM768 mTLS + PQ envelope ──▶ node-agent :7171
                                                        │  bridge network, no capabilities,
                                                        │  no daemon sockets, no panel data
                                                   NodeRuntime facade
                                                        ├─ IncusProvider (Vm, Container)
                                                        ├─ WingsProvider (Game)
                                                        ├─ MockProvider (`mock` feature)
                                                        ├─ TunnelManager + ObservedStateTracker
                                                        └─ ApplyEngine (node-config)
      host authority, one Unix socket each, node-local token files on private IPC volumes:
        firewall-executor   host net namespace, CAP_NET_ADMIN only, no TCP listener
        incus-executor      host Incus unix socket only
        docker-policy-broker host Docker socket only, allowlisted operations
        game-executor       Wings lifecycle + node-local shim credential, game network
        wings               the forked Wings process, private game network
        upnp-service        maps dynamic ports through the firewall executor over IPC
        host-facts          read-only host metrics, /proc and /sys mounted read-only
```

See [`environment.md`](environment.md) for the compose services, networks, capabilities and mounts, and [`architecture.md`](architecture.md) for the crate map.

## Transport and envelope

- **Transport:** `node-transport` builds the TLS 1.3 profile. The only accepted key-exchange group is `X25519MLKEM768`; a classical-only or downgraded peer is refused, 0-RTT and session resumption are disabled, and both sides record the negotiated group and peer identity. The TLS exporter of each connection is bound into the body envelope's key schedule.
- **Envelope:** inside TLS, `pq-envelope` re-encrypts every message body. Each connection runs a two-pass ML-KEM-768 handshake — the panel sends an ephemeral key plus a ciphertext to the node's static PQ key, the node replies with a ciphertext to the panel's ephemeral key — and the root secret mixes both shared secrets with the TLS exporter. Per-direction AES-256-GCM records use HKDF-SHA-256 keys, a deterministic sequence nonce, and AAD binding the version, content type, direction, sequence, session, exporter hash, payload length, and operation id. Sequence or tag failure closes the connection; keys rekey before `2^31` records or 32 GiB per direction. The node's static PQ key is generated on the node and its CA-signed public key object is published through the PKI; the panel holds no long-lived PQ key.
- **Framing:** the `Envelope` bidirectional RPC on the node port carries the handshake frames first, then sealed records. A record carries either a versioned typed JSON control message (`node-protocol`, protocol version 1, at most 64 KiB) or a bounded binary frame (64 KiB plaintext chunks, no base64 wrapping).
- **Control messages:** `get_capabilities`, `apply_config` / `apply_config_result`, the observed-state group `subscribe_observed_state` / `state_snapshot` / `state_delta` / `state_ack` / `pull_state_snapshot`, the tunnel group `tunnel_open` / `tunnel_opened` / `tunnel_rejected` / `tunnel_close` / `tunnel_revoked`, and `event` / `event_ack` / `error`.
- The unary RPCs of `NodeAgent` (instance, media, storage, lifecycle, network, files, backups, plus `GetNodeInfo` and `GetCapabilities`) remain in the proto and keep their parity tests during the migration; the typed control messages for capabilities, config apply, observed state, and tunnels travel through the envelope.

## Node runtime port and capability snapshot

`agent-core::NodeRuntime` is the one node-side facade over the provider registry. Operations are grouped by responsibility (`Instances`, `Resources`, `Firewall`, `System`, `Transfers`), every instance call carries an `InstanceRef` (kind plus provider id), and the node checks local ownership before touching a provider. There is no generic execute-by-string operation.

The capability snapshot is keyed by scope (`node` or an instance kind) and operation, and each entry is `Ready`, `Unavailable(reason)`, or `Unsupported`. Support is derived from the registered handlers and overlaid with live readiness, so a host without KVM reports VM creation unavailable with a reason while container creation stays ready. `GetNodeInfo` carries the same snapshot in `NodeInfo.capability_snapshot`.

## Operation safety

Every mutating request carries an `OperationContext` (operation id plus deadline). The node records terminal outcomes in a durable ledger at `operations.json` under its state directory (`LEAF_STATE_DIR`). A retry with the same id and payload replays the recorded outcome, a retry with a changed payload is refused as a conflict, and an operation past its deadline never starts. Completed records are pruned after 24 hours.

## Grants and node identity

- Each node generates its own private keys and enrolls through a CSR signed by the panel CA. Certificates are short-lived, rotate before expiry, and revocation evicts active channels.
- The panel authorizes node operations with panel-signed asymmetric grants (`leaf-kernel::grants`, Ed25519, minted through `pki::GrantSigningKey`). The node verifies with public material only (`agent-core::NodeGrantAuthority`, loaded from the `grant-verifying-key` file in the node's PKI directory): signature, audience (`leaf-node`), node, instance, action, path or object, size, expiry, and a unique id consumed once. Without the grant key every tunnel open is refused.
- The node holds no shared HMAC signing secret. File, transfer, and backup grants replacing the last shared-secret paths are still landing; until then the dev agent keeps a legacy transfer verifier fed from its development config.

## Tunnel streams

The panel authenticates and authorizes every user-facing stream and action, then mints a panel-signed capability naming the node, instance, actions, expiry, and unique id. Control and light data streams travel through the node port and the panel tunnel: stream kinds `console`, `file`, `backup`, `transfer`, `install_log`, and `events`. `TunnelOpen` is answered with `TunnelOpened` or `TunnelRejected`, both ends close with `TunnelClose`, and the panel revokes with `TunnelRevoked`.

Traffic-heavy VNC and SFTP are served directly by the node: the panel returns the node's authenticated endpoint plus the capability, the node verifies the capability with public material only, and the node consults the panel over the authenticated node channel for login and permission checks. VNC and SFTP bytes never traverse the panel. A permission, ownership, or credential change closes the matching active streams and direct sessions.

Limits apply per stream: bounded frames and in-flight bytes, idle and absolute lifetimes, and cancellation when the browser disconnects or the panel revokes. `agent-core::TunnelManager` scopes streams to a connection, and `TunnelAttachments` opens the local provider attachment per kind. Kinds without a registered attachment report the stream unavailable — attaching console, files, backups, and transfers to their local providers is still landing.

- **VNC:** QEMU VNC, RFB, and QMP bind loopback only. The node exposes an authenticated VNC endpoint (TLS) that verifies the panel-issued capability and bridges to the VM's loopback VNC socket; `POST /api/v1/servers/{id}/vnc/sessions` returns the node endpoint, a short-lived single-use capability, its expiry, and the keymap — never the node-side VNC password — and the browser connects directly to the node endpoint with the capability. A missing, expired, replayed, or revoked capability is refused by the node.
- **SFTP:** the node exposes an SFTP endpoint that requires a panel-issued capability and consults the panel for login and permissions; the panel is not in the byte path and the node serves no unauthenticated SFTP listener.
- **Wings and the shim** bind loopback or a Unix socket (`wings-shim::ShimBind` refuses any other address) and are never published.

## Node configuration and hot reload

The node owns a versioned configuration file at `/etc/leaf/config.yml` (override with `LEAF_CONFIG`) with three sections: `bootstrap` (node id, listen address, PKI paths, state directory, panel URL, credential reference, provider endpoints — a panel push never changes these), `desired` (the last accepted panel-owned revision: data roots, pools, network and subnets, firewall, features), and `applied` (the node-written revision, digest, and time).

The panel saves each change as a numbered revision with a digest and pushes the latest revision over the node port. The node validates locally, refuses stale revisions with a conflict naming its current revision, treats the same revision and digest as a no-op, and coalesces offline changes to the latest revision.

The apply engine applies subsystems in order `data_roots → pools → network → firewall → features`, writes the file through a temporary file with fsync and rename, and rolls back applied subsystems on failure. If rollback itself fails the node keeps the previous file, marks the subsystem degraded, and fails closed for new exposure; a failed firewall step preserves existing filtering and refuses new exposure. Changes that need a restart (bootstrap, PKI, provider topology, a pool driver, removing a root in use) are rejected at validation as restart-required.

Consumers read an immutable snapshot per applied revision behind a `ConfigHandle`, so a new data root or subnet takes effect for later work without restarting the agent or unrelated instances. A node-wide lock serializes applies while per-instance locks stay independent.

Data roots are named directories with purposes (`volumes`, `backups`, `archives`, `temp`, `media`) and an optional reserve. Storage pools reference a data root, and the node reports root health, capacity, and writability, so placement on an absent, full, or read-only root is refused. Wings keeps one active game volumes root per node in this change.

Secrets never appear in the configuration or in observed state; credentials are file references or delivered just in time, and keys are referenced by path. A desired document carrying a secret field is refused.

Current wiring: data roots are created and probed locally and firewall settings go through the firewall executor's Unix socket; pools, network, and features appliers are no-ops while the desired document leaves them unchanged and fail with a structured reason when a change needs executor wiring that is still landing.

## Observed state

The node owns observed facts and the panel owns desired intent. `agent-core::ObservedStateTracker` maintains one observed state per boot with a UUID boot id and a strictly increasing revision, records every change as a delta, keeps a bounded replay journal (1024 deltas by default), and answers `SubscribeObservedState` with a full snapshot followed by ordered deltas. The panel acknowledges with `StateAck`, the node replays unacknowledged deltas after a reconnect with the same boot id, a boot id change forces a fresh snapshot, `PullStateSnapshot` verifies state outside the stream, and a periodic full resync (every 5 minutes by default) bounds drift.

Observed content: node health, software versions, the capability snapshot, storage-root health, firewall enforcement (`enforced` or `unavailable` with a reason), the applied configuration revision and status, and one record per instance with its provider id, kind, and observed lifecycle `creating | installing | starting | running | stopping | stopped | failed | restoring | deleting | unknown`. The observed lifecycle stays separate from the panel's `ServerStatus`.

The panel's observed-state model (`domain-nodes`) carries the observation time of every record and derives a node's offline status from staleness; persisting those records and exposing them over HTTP are the observed-state work still landing.

## Private networks and the node firewall

Every instance owns a fixed private `/24` derived from its kind and provider id (`agent-core::firewall::PrivateNetwork`): VMs `10.100.0.0/16`, Incus containers `10.101.0.0/16`, game containers `10.102.0.0/16`, gateway `.1`, instance `.2`. Every instance also owns a fixed private IPv6 `/64` derived from the same hash octet: VMs `fd64:<octet>::/64`, Incus containers `fd65:<octet>::/64`, game containers `fd66:<octet>::/64`, gateway `::1`, instance `::2`. The provider networks and the firewall manager derive the same values, so no private addressing crosses the panel/agent boundary. A collision is refused with a validation error.

`agent-core::firewall::InstanceFirewallProvider` is the host firewall port. `nft-firewall::NftFirewallManager` implements it: it validates rules, renders one `table inet leaf` script, snapshots the previous table, applies with `nft -f -`, verifies, restores on failure, serializes mutations, and persists state to a JSON file. DNAT forwards allowed public-address ports to the private address, SNAT makes egress report the public address, the forward chain enforces default-deny with deny-before-allow ordering, bypass mode accepts all traffic for the instance, and input drops new traffic to public addresses owned by instances. For IPv6, DNAT forwards an individual public `/128` to the private IPv6 address and SNAT makes egress report it.

Instances are isolated from each other and from host-local services. The forward chain drops traffic whose source and destination are both in the instance subnet set before any accept rule, so one VM cannot reach another VM's or container's private ports even when the destination firewall is bypassed. The input chain allows DHCP and DNS to each instance's own gateway and drops other new instance-to-host traffic, so private addresses and the gateway cannot be used to reach panel, Incus, Wings, or host management services. The same holds over IPv6: DHCPv6, DNS, and neighbor discovery to the instance's own gateway are allowed, other new instance-to-host IPv6 traffic is dropped, and new traffic to owned public IPv6 addresses or prefixes is dropped.

Dynamic mappings are temporary DNAT/forward entries with a protocol, public port, private port, and expiry. `upnp-igd` serves SSDP discovery and the `GetExternalIPAddress`, `AddPortMapping`, and `DeletePortMapping` SOAP actions, resolves the source address to an instance, scopes mappings to that instance's public address, clamps leases, and removes expired entries. Mappings are refused while the instance firewall is bypassed. In the deployed node the UPnP responder is its own unprivileged `upnp-service` that maps ports through the firewall executor over private IPC.

In the deployed node the firewall executor owns nftables: it runs in the host network namespace with `CAP_NET_ADMIN` only, accepts typed desired-state operations (never raw nft scripts), applies and rolls back atomically, fails closed by preserving the last-known-good filtering and refusing new exposure, and exposes no TCP listener.

## Incus (`provider-incus`)

- The host runs the Incus daemon; the node runs none. The Incus executor is the only service holding the host Incus unix socket, and the agent reaches Incus through its configured socket path; running the agent's Incus calls through the executor's IPC is still landing.
- The `incus-client` crate (generated from the official OpenAPI, still 0.1.x) stays encapsulated in the `IncusApi` struct: the rest of the crate only knows `IncusApi`, so swapping in a custom client is a local change.
- Creating an instance first creates a per-instance bridge network named `leaf-<hash>` with the derived IPv4 `/24`, gateway `.1`, a single-address DHCP range for `.2`, `ipv4.nat=false`, and the derived private IPv6 `/64` with `ipv6.nat=false`, stateful DHCPv6, and a single-address DHCPv6 range for `::2`, then attaches the instance's `eth0` to it. Deletion is idempotent: an instance already missing from Incus still removes its per-instance bridge network and its per-instance node firewall state, and a running instance is force-stopped first. The `DeleteInstance` request carries an `InstanceRef` (kind plus provider id), so the request resolves the right provider without guessing.
- Writes return an *operation*; wait with `/1.0/operations/{id}/wait` and forward progress to the `ProgressSink`.
- Incus console and exec are websockets (`tokio-tungstenite`).
- Rebuild stops a running instance first (Incus rebuilds only stopped instances), resolves the template name through the shared image source mapping (`images:`, `ubuntu:`, or a local alias), starts the instance again to set the root password through `chpasswd` with the entry on stdin, and leaves an originally stopped instance stopped; VM root password changes wait for the guest agent after boot.
- `ListOsImages` fetches the Linux Containers curated simplestreams catalog from `https://images.linuxcontainers.org/streams/v1/images.json` through the provider's URL fetcher, filters products to the node architecture (read from Incus `/1.0` environment, falling back to the build architecture), and maps each product's newest version to its alias, distribution, release, variant, architecture, and VM/container support for Local template auto-fill in the Operating Systems admin screen. Dynamic instance creation depends on the node reaching the same simplestreams remote.
- Media downloads carry `source_kind` (`url`, `file`, or `incus`). With `incus`, `provider-incus` pulls the alias from the simplestreams image server through an Incus image-source request (`POST /1.0/images` with `source.type=image`, `mode=pull`, `protocol=simplestreams`) and creates the image under the template name; `url` and `file` keep the existing download path. `all_nodes` templates download the image to every node at creation, while `dynamic` templates (Incus-only) are stored without node downloads and create instances from the `images:<alias>` remote image source, which `image_source` resolves to the simplestreams server so Incus pulls the image on demand.
- Instance stats come from `/1.0/instances/{name}/state`: CPU is the delta of `cpu.usage` nanoseconds over wall time (percentage of one core), memory and disk come from the instance's own usage, network sums non-loopback interface counters, and the memory limit is parsed from the instance's `limits.memory` config. Wings reports each game server's own CPU, memory, and network from its server API and measures the server's data directory for disk usage, because Wings' `disk_bytes` only tracks writes made through its file manager.

## Wings (`provider-wings` + `wings-shim`)

- Wings runs as its own container on the private game network and reaches Docker only through the docker-policy-broker's policy socket. Its API answers on the game network (`http://wings:8082` from the game executor); `WingsClient` wraps its HTTP/WS calls, with the endpoint coming from the node's bootstrap configuration (the development default is `http://127.0.0.1:8082`).
- Wings fetches the server configuration and reports states by calling the panel (`remote` package in the Go code). What answers in the panel's place is `wings-shim`, using the data the agent received over gRPC. The fork points the "remote" at the shim, and the shim binds loopback or a Unix socket only.
- The provider persists each server's spec and shim record in `.leaf-servers.json` under the data directory and reloads it when the agent starts, publishing every record to the shim before Wings fetches its list. Without this file an agent restart leaves Wings unable to sync a server it still knows, and a node reboot leaves Wings with no servers to load.
- Configuration updates carry the same provider extras as creation (`name`, install script, invocation, environment, process configuration, primary address) and restore an unknown game server from the update, so a server whose state file was lost can be recovered by the panel's next configuration push. The worker pushes a game server's configuration before every power action.
- The endpoints the `remote` package calls, with the expected fields, are documented in [`wings-shim/ENDPOINTS.md`](../../backend/crates/node/wings-shim/ENDPOINTS.md). That file is the shim's source of truth; update it together with the code.
- Game containers enable `force_outgoing_ip` and run on a Docker bridge named `ip-<allocation-ip>`. Before creating the server, `WingsProvider` ensures that bridge exists with the derived fixed IPv4 and IPv6 subnets and gateways by shelling out to the Docker CLI (`provider-wings::network`), so the container keeps the private `.2` addresses; running these calls through the Docker policy broker is still landing. Deleting the server removes the bridge after Wings removes the container.
- Wings holds a node-local credential instead of a shared token, delivered through a `0600` credential file owned by the uid the agent and Wings share (`10005`); the game executor owns its lifecycle. Moving shim reports, install logs, and container status onto the node channel is still landing.

Incus instances carry the `leaf-` prefix, so a node's own instances are never mistaken for the panel's. A create without an id in the spec's extras mints one and the panel adopts what the provider reports.

## Deployment and commands

The node deploys as eight isolated compose services (profile `node`): `node-agent`, `firewall-executor`, `incus-executor`, `docker-policy-broker`, `game-executor`, `wings`, `upnp-service`, and `host-facts`. Every process runs in the foreground and logs to Docker; `docker/node-entrypoint.sh` runs one service, or supervises several with `--supervise` and stops them together. No node service mounts the panel data directory, the deployment CA, or another node's PKI material — the agent receives only its own certificate and key, the public trust material, and its config, state, and private IPC volumes.

```console
$ just node-up          # check host sockets, build the images, seed the node PKI, start the node services, wait for the agent
$ just node-shell       # a shell in the node-agent container
$ just node-init        # configure host Incus, data roots and the install network (needs sudo)
$ just node-webui       # configure the host Incus WebUI
$ just node-wings       # follow the node services' logs (agent, executors and Wings)
$ just node-down        # stop the node services; config/state volumes survive
$ just node-clean       # stop and remove the node service containers; volumes survive
$ just agent-real       # report whether the node-agent answers on 7171
```
`just node-up` is idempotent: it refuses to start when the host Incus or Docker socket is missing (printing the setup command instead), creates the IPv4-only `leaf-install` Docker bridge for install containers, issues the development CA and `node-1` certificate into `./data/pki` when missing, seeds only the node's own identity (`ca.pem`, `node-1.pem`, `node-1-key.pem`, and the grant verifying key when present) into the `node-1-pki` volume, and waits up to two minutes for the agent to answer on port 7171.

### The integration run

`just dev-real` brings the node services up with `just node-up`, seeds `node-1` and its allocations, and starts the panel; the worker heartbeat brings `node-1` online. The log lines to look for in `docker compose --profile node logs node-agent` are the agent's `leaf-agent serving`, and in the Wings service's logs `fetching list of servers from API`, `processing servers returned by the API total_configs=1` and `finished loading configuration server=<uuid>`. For a run without the panel, `cargo test -p wings-shim --test serve -- --ignored --nocapture` serves the same contract with one game server.

The mock dev stack (`just dev-up`) runs the same agent binary with `AGENT_PROVIDER=mock` in a `leaf-panel:dev` container at `agent:7171`; the panel reaches `node-1` at `node-1:7171` through the host gateway mapping.
