# Leaf

Hosting panel in the style of Virtualizor and Pelican: VPS (VMs and containers
via Incus) and game servers (a fork of Pelican Wings).

The panel owns every business rule. The browser renders what the API returns and
calls it; it decides no authorization, no state transition, and no validation
outcome on its own.

## Prerequisites

| Tool | Why |
|---|---|
| Docker with the Compose plugin | the backend toolchain, Postgres, the node runtime, and the E2E stack run in containers |
| [Bun](https://bun.sh) | the frontend, its tests and its build |
| [`just`](https://github.com/casey/just) | every command in this repository |

Nothing else goes on the host except Incus and Docker for the node. Rust, nightly with Cranelift, mold, protoc, `cargo-nextest` and `cargo-hakari` live in `docker/backend.Dockerfile`; the panel and node runtime images, with their binaries compiled during the build, are built from `docker/images.Dockerfile`. The node container runs the agent, Wings and the nftables node firewall and connects to the host's Incus and Docker sockets; Incus is installed and tuned per Linux distribution by `scripts/setup-host.sh`. A Windows workstation can still use a WSL2 guest with host-native Incus as a fallback (see [`docs/agents/environment.md`](docs/agents/environment.md)).

## First setup

```console
$ git clone --recurse-submodules <this repository>
$ just dev               # build every image, start the real-node stack, and start Vite
```

`just dev` builds every Docker image (the backend toolchain, the panel runtime and the node runtime), starts the real-node dev stack, and then starts the Vite dev server on `http://localhost:5173`. The stack runs three containers: Postgres, the panel container running both the API and the job worker, and the node container running the real-provider agent, Wings and the node firewall. The node is seeded as `node-1` at `node-1:7171` with free allocations so a VM creates a real Incus instance. `just dev-up` starts the mock stack with Postgres, the panel, and the mock agent; `just dev-logs` follows the dev stack and `just dev-down` stops it. Run `sudo bash scripts/setup-host.sh` once on the host so Incus is available at `/var/lib/incus/unix.socket`. Read [`docs/agents/environment.md`](docs/agents/environment.md) for host setup, the node container, per-instance subnets, and the firewall. Register the first account at `http://localhost:5173/register`: the first account of a fresh panel administers it.

The node container can also be managed directly: `just node-up` checks the host sockets and starts the node container (agent, Wings, nftables firewall), the same command on Linux and WSL2.

## Checks

```console
$ just verify            # everything CI runs
$ just test              # the fast in-memory suite
$ just test-db           # the database-backed suite
$ just e2e               # a clean database, the stack, the API suite, the browser suite
$ just screenshots       # ten PNGs of the panel in frontend/screenshots/
```

`just screenshots` registers a fresh account, so it clears the database itself
and tears down the stack it started. It is a review tool, not a check: the
capture runs from its own Playwright config, because the flow suite has already
created the panel's first account.

`just e2e` builds its own stack in a throwaway container against a clean
database, so it never touches a `just dev-up` stack you have running. The
browser suite runs on the host against that stack, which is why it publishes
the same API port.

## How the pieces fit

```text
browser ──HTTP/WS──> bins/api ──gRPC+mTLS──> bins/agent ──> provider-incus ──unix socket──> host Incus
   │                     │                        ├──────> provider-wings ──> Wings fork ──> host Docker
   │                     │                        └──────> nft firewall ──> host nftables
   │                     │                                                    ▲
   │                     └──> Postgres, bins/worker (jobs)                     │
   └────────────────────────────── no path to a node ─────────────────────────┘
                                                                              │
                                        wings-shim (in bins/agent) answers ───┘
                                        the remote API the fork calls
```

The panel never reaches a node except through the agent's gRPC service, and the
browser never reaches one at all. Inside the node the agent dispatches to a
provider; the crate map and the dependency rules are in
[`docs/agents/architecture.md`](docs/agents/architecture.md).

Wings fetches each server's configuration from the panel. On a node the shim
answers in the panel's place, from the data the agent received over gRPC; the
captured contract it serves is
[`backend/crates/node/wings-shim/ENDPOINTS.md`](backend/crates/node/wings-shim/ENDPOINTS.md).

## Adding a provider

A provider is one `InstanceProvider` implementation: it declares the instance
kinds it serves, and it creates, deletes, powers, reports and attaches a console
to them. The shared contract suite is what proves it behaves like the others.

1. Implement the port in `backend/crates/node/provider-<name>`.
2. Run the contract suite over a fake transport, the way `provider-incus` and
   `provider-wings` do.
3. Register it in `backend/bins/agent/src/providers.rs` behind its configuration.

`InstanceProvider`, `ProviderRegistry` and the contract suite are documented in
[`docs/agents/node.md`](docs/agents/node.md).

## Incus and Docker on one host

Incus runs on the host and each instance gets its own bridge with NAT disabled; the node firewall owns public-address NAT. Docker also creates bridges on the host, so keep the host's forwarding policy from cutting instance traffic. The fix is one rule, applied on the host:

```console
$ sudo iptables -I FORWARD 1 -i incusbr0 -j ACCEPT
$ sudo iptables -I FORWARD 1 -o incusbr0 -j ACCEPT
```

To check it, start a container in the host Incus and give it a network:

```console
$ incus launch images:alpine/3.22 net-probe
$ incus exec net-probe -- ping -c 1 1.1.1.1
```

The ping answers when the rules are in place. Persist them the way your distribution does (`iptables-persistent`, a systemd unit, or Docker's own `DOCKER-USER` chain) so a reboot does not undo the fix.

## Where the rest lives

| Question | Document |
|---|---|
| Why the crates are shaped this way | [`docs/agents/architecture.md`](docs/agents/architecture.md) |
| The HTTP surface and its conventions | [`docs/agents/rest-api.md`](docs/agents/rest-api.md) |
| Writing tests, fakes, database tests, E2E | [`docs/agents/testing.md`](docs/agents/testing.md) |
| The frontend: routing, data, components | [`docs/agents/frontend.md`](docs/agents/frontend.md) |
| The node: agent, Incus, Wings, the shim | [`docs/agents/node.md`](docs/agents/node.md) |
| The Docker node, toolchain and Windows WSL2 fallback | [`docs/agents/environment.md`](docs/agents/environment.md) |
| What is built, in what order | [`docs/agents/base.md`](docs/agents/base.md) |
| Behavior, as scenarios | [`openspec/specs/`](openspec/specs/), with each change's history in [`openspec/changes/archive/`](openspec/changes/archive/) |
| The conventions this repository runs on | [`CLAUDE.md`](CLAUDE.md) |

Recipes: `just --list`.
