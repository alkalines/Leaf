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
$ just dev               # start the live-reload panel, worker, and Vite stack
```

`just dev` starts one attached Docker Compose stack with Postgres, a one-shot preparation service that applies migrations and issues the development certificates when missing, the API, the job worker, and the Vite dev server on `http://localhost:5173`. Compose prefixes every service's logs with its service name, and Ctrl-C stops the stack. The API and worker run from the bind-mounted working tree under `cargo watch`, so editing backend source recompiles the changed crates and restarts the affected service without rebuilding a Docker image. If `data/node-config.yml` and the host Incus and Docker sockets exist, the node container joins the same stack; if the file is missing, `just dev` starts the panel, worker, and web server and prints how to create the node and start it later with `just node-up`. The panel starts with no nodes, IP groups, storage pools, or allocations. Sign in, create a node in **Admin -> Nodes**, open its detail screen, and use the **Node configuration file** card (**Copy config** or **Download config**). Save the file to `data/node-config.yml` and run `just node-up` to start the node container with the real-provider agent, Wings, and the node firewall. `just dev-up` starts the mock stack from the prebuilt panel image; save the mock node's configuration to `data/agent-config.yml` and run `just agent-up`. `just dev-logs` follows the dev stack and `just dev-down` stops it. Run `sudo bash scripts/setup-host.sh` once on the host so Incus is available at `/var/lib/incus/unix.socket`. Read [`docs/agents/environment.md`](docs/agents/environment.md) for host setup, the node container, per-instance subnets, and the firewall. Register the first account at `http://localhost:5173/register`: the first account of a fresh panel administers it.

The node container can also be managed directly: `just node-up` checks the host sockets and starts the node container (agent, Wings, nftables firewall), the same command on Linux and WSL2.

## Add a node

1. Sign in and open **Admin -> Nodes**. Create the node; when the node container runs on the same host as the panel, use hostname `host.docker.internal` (or `node` / `node-1`) and port `7171`.
2. Open the node's detail screen. The **Node configuration file** card shows the generated `config.yml` with **Copy config** and **Download config** actions. The file contains the node token and the panel's public identity keys; keep it private.
3. Save the file where the agent expects it:
   - **Dev, real node:** save it as `data/node-config.yml`, then run `just node-up`. The compose service sets `AGENT_PKI_DIR=/data/node-pki`, so the node identity persists under `data/node-pki`.
   - **Dev, mock agent:** save it as `data/agent-config.yml`, then run `just agent-up`. The mock agent persists its identity under `data/agent-pki`.
   - **Normal host or container:** save it as `/etc/leaf/config.yml` (or set `AGENT_CONFIG_PATH` to its path), make it readable only by the agent user, make `system.pki_dir` persistent and writable by the agent, and start `leaf-agent`. The node container entrypoint starts the agent for you.

On first start the agent generates its private identity and TLS key under `system.pki_dir`, enrolls with the panel using the token in `config.yml`, and stores the panel-signed identity binding there. Keep that directory across restarts and upgrades. The panel must have its own identity under `PKI_DIR/panel-identity.json` before nodes can enroll; the dev recipes create it, and in a normal deployment run `leaf-api pki init` once and mount the same `PKI_DIR` for both `leaf-api` and `leaf-worker`.

## Virtual machines

Virtual machines run in the host Incus daemon, not inside the node container. The host must expose `/dev/kvm` and have Incus configured by `sudo bash scripts/setup-host.sh` once. Without `/dev/kvm`, containers and game servers still work, but creating a VM fails in Incus.

Start the stack and the interface:

```console
$ just dev
```

`just dev` starts Postgres, applies migrations, issues the panel's development CA, client certificate, and `panel-identity.json` when missing, runs the API and worker with live reload, and serves Vite on `http://localhost:5173`. It leaves the panel unconfigured. Create a node in the panel (use hostname `host.docker.internal` and port `7171` when the node container runs on the same host), copy or download its configuration from the **Node configuration file** card, save it to `data/node-config.yml`, then run `just node-up` (or restart `just dev`, which includes the node when the file and host sockets exist). `just dev-up` is the mock stack and does not create real Incus instances.

Open `http://localhost:5173`, sign in, create the node and save its `config.yml`, start the node, then go to **Virtual machines -> New server**. Use that node, image `images:alpine/3.22`, 2 cores, 2048 MB of memory, and 10 GB of disk, leaving Template, ISO and Plan empty. The panel records the server as `provisioning`, the worker asks the node agent to create the Incus instance, and the server turns `running` after the VM boots.

The same VM through the API (the examples use `curl` and `jq`):

```console
$ curl -sS -c /tmp/leaf.cookies -H 'content-type: application/json' \
    -d '{"identifier":"admin@example.com","password":"your-password"}' \
    http://127.0.0.1:8080/api/v1/sessions
$ NODE_ID=$(curl -sS -b /tmp/leaf.cookies http://127.0.0.1:8080/api/v1/nodes \
    | jq -r '.data[] | select(.name == "node-1") | .id')
$ curl -sS -b /tmp/leaf.cookies -H 'content-type: application/json' \
    -d "{\"name\":\"vm-1\",\"kind\":\"vm\",\"node_id\":\"$NODE_ID\",\"image\":\"images:alpine/3.22\",\"cores\":2,\"memory_mb\":2048,\"disk_gb\":10}" \
    http://127.0.0.1:8080/api/v1/servers
```

### Verify the VM

Run these checks after the server turns `running`. On a host where your user is not in the `incus-admin` group, run `incus` with `sudo` or add the user to that group.

```console
$ curl -sS -b /tmp/leaf.cookies http://127.0.0.1:8080/api/v1/servers \
    | jq -r '.data[] | select(.name == "vm-1") | .status'
running
$ incus list --format csv | grep VIRTUAL-MACHINE
leaf-<provider-id>,RUNNING,,,VIRTUAL-MACHINE,0
$ ps -ef | grep '[q]emu-system'
nobody ... /usr/bin/qemu-system-x86_64 ... -name leaf-<provider-id> ...
```

The pass conditions are: the panel reports the server `running`, `incus list` shows a `VIRTUAL-MACHINE` in `RUNNING` state, and the host has a `qemu-system-x86_64` process for the instance. The instance name starts with `leaf-` followed by the provider id assigned by the panel, not necessarily the server id.

The VM guest gets a private address from its per-instance subnet (`10.100.0.0/16` for VMs, gateway `.1`, instance `.2`). The node firewall owns public-address NAT and the host's `FORWARD` policy must accept the Incus bridge, as described in [Incus and Docker on one host](#incus-and-docker-on-one-host).

### VM console

Open the VM and go to **Console**. A VM defaults to noVNC: the panel opens a VNC session with the node, proxies the websocket at `/api/v1/servers/{id}/vnc` to the node's QEMU websocket, and passes the generated VNC password to noVNC. The VNC display, websocket and QMP ports are derived from the instance name; the websocket listens on `0.0.0.0` in the range `10000..10399`, and QMP and the RFB display stay on loopback.

The owner or an administrator can store a VNC password with the API. The password is encrypted and applies to every later session; RFB truncates it to eight characters:

```console
$ curl -sS -b /tmp/leaf.cookies -X PUT -H 'content-type: application/json' \
    -d '{"password":"vncpass1"}' \
    http://127.0.0.1:8080/api/v1/servers/<server-id>/vnc/password
```

If the console does not attach, check the node logs with `just dev-logs`, confirm the VM is running, and confirm the node can reach the host QEMU websocket on the port returned by `POST /api/v1/servers/{id}/vnc/sessions`.

### Troubleshooting VMs

- **Node exits with a missing node configuration:** the node agent reads its identity and token from `data/node-config.yml`. Create a node in the panel, use **Download config** or **Copy config** in its **Node configuration file** card, save it to `data/node-config.yml`, then run `just node-up` (or `just agent-up` for the mock stack).

- **`just node-up` reports a missing socket:** run `sudo bash scripts/setup-host.sh` on the host for Incus and start Docker on the host for `/var/run/docker.sock`.
- **`virtual machines UNAVAILABLE` or VM creation fails:** confirm `/dev/kvm` exists on the host and is usable. Containers and game servers keep working without KVM.
- **Panel cannot write `/data/logs` on WSL with the checkout under `/mnt/c`:** create `data/logs` from inside WSL, not from Windows, so the container user can write to it.

### Agent VM prompt

Copy this prompt into an agent session started at the repository root to create and verify a VM on an already running stack:

```text
Create and verify one virtual machine named vm-1 on node-1 using the "Virtual machines" section of README.md. Work only against the running panel API or the panel interface; leave tracked repository files unchanged, do not commit or push, and report code defects instead of patching them.

Probe first: GET http://127.0.0.1:8080/api/v1/health, docker compose --profile watch --profile dev --profile node ps, the node status in GET /api/v1/nodes, and incus list on the host. Do not assume the stack, the node, or /dev/kvm exists.

Guardrails: do not run sudo yourself; when a command needs root, print it for the user and stop. Do not delete existing VMs or volumes. Use the credentials or session cookie the user provides; when none is available, stop and print the exact values for the user to enter in the panel.

Steps and completion criteria:
1. Confirm node-1 is online in the panel and /dev/kvm exists on the host. Done when the node status is online.
2. Create vm-1 on node-1 with image images:alpine/3.22, 2 cores, 2048 MB of memory and 10 GB of disk, leaving Template, ISO and Plan empty. Done when POST /api/v1/servers returns 202 or the interface accepts the server.
3. Wait for the server status to become running. Done when GET /api/v1/servers reports vm-1 as running.
4. Verify the Incus instance: incus list shows a VIRTUAL-MACHINE in RUNNING state for the VM. Done when the state and type match.
5. Open a VNC session with POST /api/v1/servers/{id}/vnc/sessions and confirm it returns a port in 10000..10399. Done when the response is 200 and the node's websocket port is reachable from the panel network.

Report at the end: the exact commands you ran, their outputs, a PASS/FAIL line for every check above, the server id, the Incus instance name, and every step that could not be completed with the failing command and its output.
```

## Checks

```console
$ just verify            # everything CI runs
$ just test              # the fast in-memory suite
$ just test-db           # the database-backed suite
$ just e2e               # a clean leaf_e2e database, the stack, the API suite, the browser suite
$ just screenshots       # ten PNGs of the panel in frontend/screenshots/
```

`just screenshots` registers a fresh account, so it clears the database itself
and tears down the stack it started. It is a review tool, not a check: the
capture runs from its own Playwright config, because the flow suite has already
created the panel's first account.

`just e2e` builds its own stack in a throwaway container against a clean
database, so it never touches a `just dev` or `just dev-up` stack you have
running. The browser suite runs on the host against that stack, which is why it
publishes the same API port.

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
