# Proposal

## Why

The development stack runs four containers beside the frontend: Postgres, the API, the job worker, and a node container that owns a systemd-managed Incus daemon, a nested Docker daemon, Wings, and an agent started by hand. Incus is installed inside the node image instead of using the host's Incus socket, so virtualization is coupled to a container image rather than the Linux distribution that actually supplies its kernel, KVM, and packages. Wings and the agent log outside Docker's log stream, and the node's networking exposes allocations directly on the host instead of owning public addresses behind a node firewall.

The panel already has server firewall rules and a firewall page, but the node providers report instance firewalls as unsupported. VMs and game containers therefore cannot expose a chosen port on a public address, cannot hide management ports behind default-deny filtering, and cannot return their public address on egress.

## What Changes

- **Three-container dev stack:** the dev stack runs Postgres, one panel container running both `leaf-api` and `leaf-worker`, and one node container (or the mock agent for the mock stack), plus the Vite web server. No separate worker or standalone real-agent container.
- **Single node container on host sockets:** the node container runs the agent and Wings as foreground processes that log to Docker logs. It mounts the host's Incus unix socket and the host Docker socket; it no longer runs Incus, QEMU, systemd, or a nested Docker daemon. Host Incus is installed and tuned per Linux distribution by a host setup script.
- **Per-instance private subnets:** every VM, Incus container, and Pelican game container gets a dedicated fixed private IPv4 subnet and private address. VMs and Incus containers use a per-instance Incus bridge; Pelican containers use a per-container Docker bridge with a fixed subnet. Public addresses are never assigned directly to an instance.
- **Node firewall with public-IP NAT and tenant isolation:** a node firewall service in the agent owns public addresses and forwards traffic between a public address and an instance's private address using nftables. Rules allow or deny ports (for example RDP on 3389), outbound traffic is source-NATed to the public address so egress sees the public IP, inbound traffic is default-deny when the firewall is enabled, and instances cannot reach other instances or host-local services over private addresses.
- **Bypass and UPnP:** disabling a server firewall puts the instance in bypass mode so traffic flows through. A minimal UPnP IGD responder accepts temporary port mappings from instance addresses, scoped to that instance's public address, with protocol, port, and TTL validation; expired mappings are removed.
- **Panel wiring:** server firewall rules and the existing disable action reach the node firewall over the agent protocol, carrying the server's kind and assigned public address. Providers create the matching per-instance private networks.

## Capabilities

### Modified Capabilities

- `dev-environment`: three-container dev stacks, combined panel process, host-socket node container, and host Incus setup.
- `node-runtime`: host-native Incus over the mounted socket, single node container logging to Docker, per-instance fixed subnets, and the node firewall runtime.
- `firewall`: public-IP instance firewall, default-deny allow rules, source NAT, tenant isolation between instance subnets and from host services, bypass mode, dynamic UPnP mappings, and agent-backed server firewall operations.
- `agent-protocol`: instance firewall apply/remove/read and dynamic mapping operations carrying instance kind and public address.

## Impact

`docker-compose.yml`, `docker/images.Dockerfile`, `docker/*.sh`, `justfile`, `scripts/`, `docs/agents/environment.md`, `docs/agents/node.md`, `README.md`, `backend/crates/node/agent-core`, a new `backend/crates/node/nft-firewall` crate, a new `backend/crates/node/upnp-igd` crate, `backend/crates/node/agent-grpc`, `backend/crates/proto`, `backend/bins/agent`, `backend/crates/node/provider-incus`, `backend/crates/node/provider-wings`, `backend/crates/domain/domain-nodes`, `backend/crates/infra/agent-client`, `backend/crates/app/app-firewall`, `backend/crates/http/http-core`, `backend/bins/api`, and the affected OpenSpec specs. No billing work, no new external service, and no change to the panel HTTP routes or response shapes.
