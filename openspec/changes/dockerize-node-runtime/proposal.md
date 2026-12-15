# Proposal

## Why

The node half of the system (Incus, Docker, the Wings fork) is reachable only through `scripts/setup-wsl.sh` and three `wsl -d Ubuntu` recipes, so on the Linux workstation where this repository actually lives — and for every CI runner that is not Windows — there is no path to a real node at all. Docker on the host is the one service every environment shares, and Incus-in-a-container is workable when the container is privileged and given `/dev/kvm` and the host cgroups, so the node runtime can move into compose services that work identically on Linux and WSL2. On Linux the Docker path is the only documented path: the WSL recipes exist as a fallback for Windows workstations that want host-native Incus inside the guest, and are never the primary instructions there.

## What Changes

- New `docker/node.Dockerfile`: a systemd-enabled Ubuntu image carrying Incus (with `qemu`, `ovmf`, `qemu-system-modules-spice`, `dnsmasq`), Docker (for Wings), and the Wings fork built at image-build time — the same package set as `scripts/setup-wsl.sh`, in a container.
- `docker-compose.yml`: a long-lived `node` service (privileged, `/dev/kvm` passthrough, host cgroup mounts, a volume for `/var/lib/incus`, a published agent port) and the Wings binary carried in the `wings-out` volume already used by `wings-build`.
- `docker/node-*.sh` entrypoint scripts: `node-init.sh` idempotently boots systemd, starts Incus and Docker, creates the `leaf` pool / `incusbr0` network / default profile, writes `/etc/pelican/config.yml`, and builds Wings into the volume; `node-agent.sh` runs the real-provider agent against the container's Incus socket; `node-wings.sh` runs the fork as root against the shim.
- `justfile`: `node-up` (build + create + init), `node-init`, `node-shell`, `node-wings`, `node-down`, and `node-clean`; `agent-real` runs inside the `node` container instead of assuming a host Incus socket; the WSL recipes (`setup-node`, `incus-status`, `wings`) become a Windows-only fallback (`setup-node-wsl` and friends), not a path Linux documentation ever points at.
- `docs/agents/environment.md` and `README.md` rewritten to the Docker-node layout; `scripts/setup-wsl.sh` kept, renamed in its recipe to `setup-node-wsl`, for Windows workstations that want host-native Incus in the guest.
- **BREAKING** (environment only, no code): `just agent-real` changes from a host-cargo run against a host Incus to a containerized run; the node's agent port moves from implicit host socket to a published compose port.

## Capabilities

### New Capabilities

- `node-runtime`: the node environment as an operable unit — bring-up, teardown, reset, and the guarantees a developer or CI relies on (idempotent bring-up, clean reset, identical behavior on Linux and WSL2, and graceful degradation when `/dev/kvm` or nesting is unavailable).

### Modified Capabilities

(none — the `agent.v1.NodeAgent` protocol, mTLS and provider behavior are unchanged; where the agent runs is `node-runtime` behavior, and `agent-protocol` has no main spec yet)

## Impact

- `docker/node.Dockerfile`, `docker/node-init.sh`, `docker/node-agent.sh`, `docker/node-wings.sh` (new).
- `docker-compose.yml` (`node` service, `wings-out` volume reuse), `justfile` (node recipes, `agent-real`), `scripts/demo-stack.sh` untouched.
- `backend/` code: none. The agent already reads `AGENT_*` environment variables and the Incus socket path from config; only its launch environment changes.
- Docs: `docs/agents/environment.md`, `docs/agents/node.md`, `README.md`, `docs/agents/base.md`.
- Risks accepted in design: the node container is privileged (host-coupled, not a security boundary); nested Docker (Wings needs it) depends on host kernel support; VMs need host `/dev/kvm` — containers and game servers work without it, and the change states that plainly.
