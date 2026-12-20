# Design

## Context

See `proposal.md` for motivation. The current dev stack in `docker-compose.yml` has six services: `postgres`, `backend`, `panel`, `agent`, `worker`, and `node`. `just dev-real` starts `postgres`, `panel`, `worker`, and `node`, then runs `node-agent.sh` inside the node container with `docker compose exec` and redirects its output to `./data/logs/node-agent.log`. The node image boots systemd, starts Incus and a nested Docker daemon, and writes `/etc/pelican/config.yml` in `node-init.sh`. Wings and the agent therefore log outside Docker's log stream, and the node's Incus state lives in a Docker volume.

On the panel side, `FirewallService` pushes server rules through `NodeGatewayParity::apply_firewall`; both real providers answer `Unsupported`. The frontend server firewall page already supports allow/deny rules, port presets, and a Disable firewall action that calls `DELETE /api/v1/servers/{id}/firewall`. Server addresses come from IP pools and are available through `ServerAddressAllocator`.

## Goals / Non-Goals

**Goals:**

- Make the dev stack three containers plus the Vite web server, with every node process logging to Docker.
- Run Incus on the host OS and reach it from the node container over the mounted unix socket.
- Give every instance a dedicated fixed private subnet and keep public addresses on the node firewall.
- Implement a real nftables-backed instance firewall with public-IP DNAT/SNAT, default-deny inbound rules, bypass mode, and dynamic mappings.
- Keep the existing server firewall HTTP API and UI behavior compatible.

**Non-Goals:**

- IPv6 NAT or IPv6 per-instance subnets; the first implementation manages IPv4 public addresses and IPv4 private subnets.
- Full UPnP device discovery, NAT-PMP, PCP, or a web UI for dynamic mappings; only the IGD port-mapping actions needed by instances are served.
- Replacing the existing `add-node-firewall` UFW host-firewall change; that change owns host-level UFW, while this change owns per-instance public-IP NAT and filtering.
- Adding new panel routes or changing `ServerFirewallView` response fields.

## Decisions

### Dev topology: three containers and one panel entrypoint

`postgres`, `panel`, and `node` are the real dev stack; `just dev-up` runs `postgres`, `panel`, and the mock `agent` instead of `node`. The panel image is distroless, so it copies a static BusyBox `/bin/busybox` and a `panel-entrypoint.sh` that starts `leaf-worker` and `leaf-api`, forwards both logs to stdout/stderr, and exits when either exits. The `worker` compose service is removed; the panel container runs both binaries. This keeps one process per container out of the dev workflow while preserving the separate worker binary for production deployments.

### Node container on host sockets

The node image drops systemd, Incus, QEMU, OVMF, dnsmasq, and the nested Docker daemon. It carries `leaf-agent`, `wings`, `nft`, `iproute2`, `bash`, `ca-certificates`, and the Docker CLI (static binary copied from `docker:cli`) for network provisioning. The container runs with `network_mode: host`, `cap_add: [NET_ADMIN, NET_RAW]`, mounts `/var/lib/incus:/var/lib/incus` and `/var/run/docker.sock:/var/run/docker.sock`, and runs `node-entrypoint.sh` which starts Wings and the agent as child processes. Both inherit stdout/stderr so `docker compose logs node` shows them. Wings' API listens on `127.0.0.1:8082` to avoid colliding with the panel's published `127.0.0.1:8080`; the shim stays on `127.0.0.1:8081`.

Host Incus is configured by `scripts/setup-host.sh` (and the existing WSL2 setup path), which installs Incus for the distribution, enables `incus.socket`, creates the `leaf` dir pool, `incusbr0`, and default profile. `just node-up` checks for the host socket before starting the container and prints the exact host command when it is missing. `just node-webui` talks to the host Incus daemon directly instead of a container-local daemon.

### Private subnet derivation and provider networks

A deterministic `PrivateNetwork` value object in `agent-core` derives a fixed `/24` from the instance kind and provider id: `10.100.0.0/16` for VMs, `10.101.0.0/16` for Incus containers, and `10.102.0.0/16` for game containers, with the last two octets taken from an FNV-1a hash of the provider id. The gateway is `.1` and the instance address is `.2`. The same derivation is used by the providers and the firewall manager, so no extra database table is needed and an instance keeps its subnet across restarts. A collision is detected when the firewall manager registers two instances on the same subnet and returns a validation error instead of silently merging them.

`provider-incus` creates a per-instance Incus bridge network named `leaf-<id>` with `ipv4.address=<gateway>/24`, `ipv4.nat=false`, `ipv4.dhcp.ranges=<instance>-<instance>`, and `ipv6.address=none`, attaches the instance's `eth0` to it, and deletes it when the instance is deleted. `provider-wings` enables `force_outgoing_ip` in the server allocations and ensures the Docker network `ip-<allocation-ip>` exists with the derived subnet and gateway before asking Wings to create the server; Docker assigns the first container address `.2`. Because the network is created with a fixed subnet and one server owns it, the container keeps a fixed private address. Public addresses never appear on these networks.

### nftables firewall model

The node firewall is a single `table inet leaf` managed atomically by `nft -f -`. The rendered script creates the table and its base chains in one transaction:

- `prerouting` (nat, dstnat): for each instance with a public address, DNAT the public address to the private address for every allowed port or dynamic mapping. In bypass mode, DNAT all protocols and ports for that public address.
- `postrouting` (nat, srcnat): source-NAT traffic from each instance subnet to its public address on the node uplink, so `myip.com` returns the public address.
- `forward` (filter): drop traffic whose source and destination are both instance subnets before any accept rule, so instances cannot reach each other or bypass another instance's firewall; accept established/related traffic and outbound traffic from instance subnets; accept inbound traffic to an instance private address only for allowed ports or dynamic mappings; drop other inbound traffic to an enforced instance subnet; accept public-address traffic for a bypassed instance subnet while keeping instance-to-instance isolation. Unrelated forwarding is left untouched by returning before the instance rules.
- `input` (filter): allow DHCP and DNS to each instance's own gateway, drop other new traffic from instance subnets to host-local services, and drop new traffic addressed to a public address owned by the node unless it is part of an instance mapping, so node management services are not reachable through tenant private or public addresses.

Rules are validated in Rust before rendering: IPv4 addresses and CIDRs, public address not in a private subnet, private address inside its subnet, unique public addresses and subnets, protocol tcp/udp/icmp/any, port ranges 1..=65535 with start <= end, and no ports on ICMP. Deny rules are emitted before allow rules for the same instance. The adapter snapshots the previous table with `nft list table inet leaf`, applies the new script, verifies it with a second list, and restores the snapshot on failure. Mutations are serialized behind an async mutex. When `nft` is missing or returns a permission error, the manager reports the firewall unavailable with the reason and leaves other agent operations working.

### Dynamic mappings and UPnP

Dynamic mappings are part of the firewall state: instance id, public port, private port, protocol, expiry, and description. They are rendered exactly like allow rules and are pruned by expiry on every mutation and by a periodic agent task. The UPnP IGD crate serves the SSDP discovery reply and the `GetExternalIPAddress`, `AddPortMapping`, and `DeletePortMapping` SOAP actions. It resolves the calling instance by source address against the firewall manager's private addresses, refuses requests from non-instance addresses, ignores attempts to map another instance's public address, clamps TTL to a configured maximum, and only accepts TCP/UDP. UPnP mappings are allowed only while the instance firewall is enabled; a disabled firewall already passes all traffic.

### Panel compatibility and public address propagation

The existing server firewall routes stay unchanged. `PUT /api/v1/servers/{id}/firewall/rules` sends the rules and enables filtering; `DELETE /api/v1/servers/{id}/firewall` clears the stored rules and puts the node firewall in bypass mode, which matches the frontend's Disable firewall action. `FirewallService` receives an optional `ServerAddressAllocator`; when it is present, `push` sends the server's primary IPv4 address as the public address and the server kind as the instance kind. The agent derives the private subnet from the kind and provider id. The proto fields are additive, so existing clients remain compatible. The mock agent keeps deterministic in-memory firewall state for tests.

## Risks / Trade-offs

- [Host Incus socket permissions] The node container runs as root, but the host socket may be group-restricted; the setup script and runbook must state the socket path and required access, and `just node-up` must fail with a clear message rather than starting a half-working node.
- [Docker host socket grants host-level power] Wings already manages host containers; mounting the socket into the node container is equivalent to running Wings on the host, which is the intended deployment model but is a host-coupling decision that must be documented.
- [Deterministic subnet hash collisions] Two instances can hash to the same `/24`; the firewall manager refuses the second registration and reports a validation error. The alternative of a database-backed subnet table adds migration and panel coupling; the deterministic scheme is sufficient for the first version and keeps provider and firewall derivation identical.
- [nftables coexists with Docker and Incus] Both create their own NAT and forward rules. The `leaf` table only matches instance subnets and public addresses and returns for unrelated traffic; Docker/Incus NAT on the per-instance bridges must be disabled where the node firewall owns NAT, which is why Incus networks set `ipv4.nat=false` and Docker networks are created without masquerade. Inter-instance isolation is enforced by matching both source and destination against the rendered instance subnet set; source-address spoofing remains possible until per-bridge ingress matching is added.
- [Instance isolation and host services] The forward drop runs before established/related acceptance, so an existing connection cannot bypass isolation after a rule change. Input drops new instance-to-host traffic except DHCP and DNS to the instance's own gateway; this deliberately removes direct instance access to host management ports and other host-local services.
- [Container network creation depends on Docker CLI] The node image copies the static Docker CLI and talks to the mounted host socket; if the socket is missing or the network already has a conflicting subnet, server creation fails with the Docker error instead of silently falling back to a shared network.

## Testing

`agent-core` tests cover `PrivateNetwork` derivation, uniqueness validation, firewall rule validation, and the mock firewall contract. `node/nft-firewall` tests render nftables scripts for VMs and containers, allow/deny ordering, port ranges, source NAT, bypass mode, dynamic mappings and expiry, validation failures, unavailable `nft`, rollback, and serialized mutations using a fake command runner. `agent-grpc` tests cover proto mapping for the extended firewall requests and mTLS rejection. Provider tests cover Incus per-instance network creation/deletion and Wings Docker network creation. `app-firewall` and `agent-client` tests cover public-address and kind propagation and bypass mapping. `node/upnp-igd` tests cover SSDP replies, SOAP action parsing, source-address scoping, TTL clamping, and refusal paths. Dev-stack changes are checked with `docker compose config` and the documented host probes when Docker is reachable.
