# Environment: Docker toolchain and node runtime

Three things live outside the panel: the **toolchain** that compiles, lints and tests the backend, the **host services** (Incus and Docker) that supply virtualization and containers, and the **node runtime** — the isolated node services that run the agent, the executors, and Wings. Only the toolchain is needed to build. On Windows, a WSL2 guest with host-native Incus remains available as a fallback; on Linux the Docker node is the path.

## Toolchain (Docker)

The backend builds inside `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`. Nothing else is required on the host — no Rust, Go, mold or protoc.

```console
$ just build-toolchain
$ just test
```

`just build-toolchain` builds the image with the host uid/gid, so files written into the checkout by `cargo fmt`, `cargo hakari generate` or `just gen-api` belong to you. The repository is bind-mounted at `/workspace`; `CARGO_HOME` and the target directory live in the `cargo-cache` volume at `/cargo`, which is what makes a second `just test` reuse the dependency build instead of compiling it again.

The image sets `SQLX_OFFLINE=true`. `apalis-postgres` validates its SQL with `query_file!` macros at compile time and ships a `.sqlx` cache; without the flag the macros want a live Postgres, so a clean checkout cannot compile at all. Queries the panel runs are unaffected.

Every recipe that runs cargo does it through `docker compose run`, so the same commands work from a shell, from CI or from an agent: `just fmt`, `just fmt-check`, `just lint`, `just test`, `just hakari`, `just gen-api`, `just migrate` and `just pki-init`. The runtime images are built separately by `just build-images`.

## Dev stack

The panel runtime image (profile `dev`, built by `docker/images.Dockerfile` target `panel`) carries `leaf-api`, `leaf-agent`, `leaf-worker` and `db-migration` compiled during the Docker build, plus BusyBox for its entrypoint. The Rust build stage keeps the Cargo registry and target directory in BuildKit cache mounts, so rebuilding after a backend source edit reuses the downloaded crates and compiled dependencies and recompiles only changed crates. The default entrypoint runs `leaf-worker` and `leaf-api` together so both log streams appear in `docker compose logs panel`; passing a command to `docker compose run panel …` runs that command instead.

- `just dev-up` starts the mock stack with three containers: Postgres, the panel (API and worker), and the mock `agent` at `agent:7171`.
- `just dev-real` starts the real-node stack: Postgres, the panel (API and worker), and the isolated node services (agent, executors, Wings, UPnP, host facts). The panel maps `node-1` to the host gateway so it reaches the node agent on port 7171 over the post-quantum mTLS transport.
- `just dev` builds every Docker image, runs `dev-real`, and starts the Vite dev server with `just web` on `http://localhost:5173`.

`just dev-up` issues the development certificates when missing, applies migrations, reconciles the mock node `agent` at `agent:7171` and seeds free allocations before starting the services, then waits for the health route and for the worker heartbeat to bring the mock node online. `just dev-real` runs `just node-up` first (which builds the images, seeds the node's own PKI, and starts the node services), applies migrations, stops the mock agent, seeds `node-1` at `node-1:7171` with allocations on the host's IPv4 address (override with `LEAF_NODE_IP`), starts the panel, and waits for the worker heartbeat to bring `node-1` online. `just dev-logs` follows the stack and `just dev-down` stops it.

## Host services (Incus and Docker)

Incus runs on the host, not inside the node services, so the virtualization stack follows the distribution's kernel, KVM and packages. `scripts/setup-host.sh` installs Incus, QEMU, OVMF and dnsmasq for Debian/Ubuntu, Arch and Fedora, enables `incus.socket` and `incus`, creates the `leaf` dir pool, the `incusbr0` network and the default profile, and publishes the Incus HTTPS API on `:8443`. It also creates the data-root directories the node services use (`/var/lib/leaf`, `/var/lib/leaf/volumes`, `/var/lib/leaf/backups`, `/run/leaf`, and the Wings paths `/var/lib/pelican/volumes`, `/var/lib/pelican/archives`, `/var/lib/pelican/backups`, `/tmp/pelican` owned by the Wings UID 10005), creates the IPv4-only `leaf-install` Docker bridge when Docker is reachable, and prints the Incus and Docker socket group ids so `INCUS_GID` and `DOCKER_GID` can be exported when they differ from the compose default 999.

```console
$ sudo bash scripts/setup-host.sh   # or: just node-init
```

`just node-up` checks for `/var/lib/incus/unix.socket` and `/var/run/docker.sock` before starting anything and prints the host setup command or the Docker start hint when a socket is missing. It also refuses to start when a Wings data root (`/var/lib/pelican`, `/tmp/pelican`) is missing or not owned by the Wings uid `10005`; `setup-host.sh` creates them and converges the ownership of content an earlier root-run Wings wrote. Docker must be running on the host for the game runtime.

## Node services (Docker)

The node is a set of compose services (`docker-compose.yml`, profile `node`) built from `docker/images.Dockerfile` target `node`: a Debian runtime carrying `leaf-agent`, the six executor binaries (`firewall-executor`, `incus-executor`, `docker-policy-broker`, `game-executor`, `upnp-service`, `host-facts`), the forked Wings binary, `nft`, `iproute2` and the static Docker CLI. It carries no Incus daemon, QEMU, systemd or nested Docker daemon.

| Service | Network | Capabilities | Host access |
|---|---|---|---|
| `node-agent` | `node-net` bridge, publishes `7171` | none (`cap_drop: ALL`), runs as uid `10005` | own PKI, config, state and IPC volumes only |
| `firewall-executor` | host network namespace, no TCP listener | `CAP_NET_ADMIN` only | `nft` and its firewall state volume |
| `incus-executor` | none | none | host `/var/lib/incus/unix.socket` only |
| `docker-policy-broker` | none | none | host `/var/run/docker.sock` only |
| `game-executor` | `game-net` (internal) | none | game data roots, Wings credential, broker socket |
| `wings` | `game-net` (internal) | none | `/var/lib/pelican`, `/tmp/pelican`, broker socket |
| `upnp-service` | none | none | IPC only; maps ports through the firewall executor |
| `host-facts` | none | none | `/proc` and `/sys` mounted read-only, IPC only |

The agent holds no Docker or Incus socket, no host networking, and no added capabilities; Docker and Incus sockets are root-equivalent and live only in their executors. Every private IPC volume carries a node-local `token` file that `docker/node-entrypoint.sh` creates atomically on first use and exports as the matching executor token variable; the services never fall back to plaintext or TCP. No node service mounts the panel data directory (`./data`), the deployment CA private key, `/var/lib/incus` as a directory, or another node's PKI material.

`just node-up` seeds only the node's own identity into the `node-1-pki` volume: `ca.pem` (public trust that verifies the panel), `node-1.pem` and `node-1-key.pem` (the node's certificate and key, issued from the development CA when missing), and `grant-verifying-key` when present. The node generates its own post-quantum key into the same volume on first start.

The node's named volumes survive `node-down` and `node-clean`:

| Volume | Mounted at | Holds |
|---|---|---|
| `node-1-config` | `/etc/leaf` | the node's `config.yml` (bootstrap, desired, applied) |
| `node-1-pki` | `/etc/leaf/pki` | the node's own certificate, key, PQ key, trust, grant verifying key |
| `node-1-state` | `/var/lib/leaf` | node state, including the operation ledger `operations.json` |
| `node-1-wings-config` | `/etc/pelican` (read-only in `wings`) | the Wings config template the entrypoint renders from |
| `node-1-secrets` | `/run/secrets` (read-only) | the Wings credential file (a token id line and a token line) |
| `incus-ipc`, `docker-broker-ipc`, `game-ipc`, `host-facts-ipc`, `upnp-ipc` | `/run/leaf/*` | private IPC sockets and token files |

The `game-executor` keeps the node-local shim credential at `/run/leaf/game/wings-credential` on the `game-ipc` volume, and `wings` reads its credential from `/run/secrets/wings-credential`. The agent and Wings run as the same uid (`10005`) because the credential file is mode `0600`: the process that creates it and the process that reads it must be the same user, and a root agent would still be refused, since the node services drop every capability including `CAP_DAC_OVERRIDE`. `just node-up` seeds the inputs a fresh node needs in one raw `docker run` that keeps `CAP_CHOWN`: it installs the repo's Wings config template (`docker/wings-config.yml`) into `node-1-wings-config`, hands the node volumes (`/etc/leaf`, `/var/lib/leaf`, `/run/secrets`) to uid `10005`, and creates `node-1-secrets/wings-credential` when missing with owner `10005:10005` and mode `0600`. `docker/node-entrypoint.sh` refuses to start Wings when the template or the credential is missing or mis-permissioned.

The host bind mounts for `/var/lib/pelican` and `/tmp/pelican` keep Wings' paths identical inside and outside the container, because the host Docker daemon bind-mounts Wings' server data directory, its generated `passwd`/`group` and machine-id files, and the install script directory when it creates game and installer containers. `docker/node-entrypoint.sh` runs one service in the foreground, or supervises several with `--supervise` and stops them together on a signal; both log to Docker's stdout/stderr without file redirects.

The Wings template (`docker/wings-config.yml`) redirects Wings' log, passwd, and machine-id paths into `/var/lib/pelican` for the same reason: Wings runs as uid `10005` and cannot write `/var/log/pelican` or `/etc/pelican`, and the passwd, group, and machine-id files are Docker bind sources the host daemon resolves on the host, so they must live under the data root the wings service shares with the host.

```console
$ just node-up          # check host sockets, build the images, seed the node PKI, start the node services, wait for the agent
$ just node-shell       # a shell in the node-agent container
$ just node-init        # run scripts/setup-host.sh on the host (needs sudo)
$ just node-down        # stop the node services; config, state and PKI volumes survive
$ just node-clean       # stop and remove the node service containers; the named volumes survive
$ just node-webui       # configure the host Incus WebUI
$ just agent-real       # report whether the node-agent is listening on 7171
$ just node-wings       # follow the node services' logs (agent, executors and Wings)
$ just dev-logs         # follow the panel, mock agent and node services together
```

The agent answers on port 7171 on the `node-net` bridge; QEMU VNC, RFB, and QMP bind loopback only, the Wings API and shim bind loopback or the private game network, and no VNC, Wings, shim, or SFTP listener is published. The node image has no `/dev/kvm` dependency: VMs run in the host Incus daemon and use the host's KVM. When the host exposes no usable KVM, creating a VM reports unavailable with a reason while containers and game servers keep working.

| Piece | Where | Notes |
|---|---|---|
| Panel API, worker, agent binary | Docker (`panel` image) | compiled in `docker/images.Dockerfile`; `just dev-up` runs them |
| Incus daemon | Host | containers and VMs, host KVM, per-instance bridges |
| Docker daemon | Host | game containers, per-container bridges |
| Agent and executors | Docker (`node` profile) | agent on a bridge; one narrow executor per host authority |
| Wings fork | Docker (`node` profile, `wings` service) | private game network, Docker through the policy broker |
| `wings-shim` | served by the node | answers Wings' remote API on loopback or a Unix socket |
| `nft` node firewall | `firewall-executor` | host network namespace, `CAP_NET_ADMIN` only |
| Incus state | Host `/var/lib/incus` | not a container volume |

## Per-instance networking and firewall

Every instance gets a dedicated private `/24`: VMs use `10.100.0.0/16`, Incus containers `10.101.0.0/16`, and game containers `10.102.0.0/16`, derived from the instance kind and provider id. The gateway is `.1` and the instance address is `.2`. Incus instances attach to a per-instance bridge with `ipv4.nat=false`; Pelican containers attach to a per-container Docker bridge with a fixed subnet and gateway. Public addresses never appear on instance interfaces.

The node firewall renders one `table inet leaf` and applies it atomically with `nft -f -`. In the deployed node the firewall executor owns nftables: it runs in the host network namespace, accepts only typed desired-state operations, and persists state on the `firewall-state` volume at `/var/lib/leaf/firewall/state.json` (the bootstrap default is `/var/lib/leaf/firewall-state.json`). When `nft` is missing or unusable the node reports the instance firewall unavailable and keeps other operations working.

The UPnP responder runs as its own unprivileged `upnp-service` (`LEAF_UPNP_ENABLED`, on by default) and maps dynamic ports through the firewall executor over private IPC. It accepts mappings only from instance private addresses, scopes them to that instance's public address, clamps leases, and removes expired mappings. Set `LEAF_FIREWALL_UPLINK` to the egress interface when it is not `eth0`.

## Incus resources

```
pool   leaf     dir driver, /var/lib/incus/disks/leaf
net    incusbr0 10.210.0.1/24, NAT on, IPv6 off (host default profile)
profile default root → leaf, eth0 → incusbr0
```

Per-instance bridges (`leaf-<hash>`) are created with `ipv4.nat=false` and a single-address DHCP range so the instance keeps `.2`; the node firewall owns NAT for them.

## Wings

The fork is a git submodule at `node/wings`. `docker/images.Dockerfile` compiles it in the `wings-build` stage and copies the binary into the node image at `/usr/local/bin/wings`, so the node image has no Go toolchain at runtime. Clone with submodules or run:

```console
$ git submodule update --init node/wings
$ just node-up
```

The remote contract the shim must satisfy, captured from the fork's own debug output:

```
GET http://127.0.0.1:8081/api/remote/servers?page=0&per_page=50
Authorization: Bearer <token_id>.<token>
User-Agent: Pelican Wings/v<version> (id:<token_id>)
Accept: application/json
```

The full endpoint list belongs in [`wings-shim/ENDPOINTS.md`](../../backend/crates/node/wings-shim/ENDPOINTS.md). Wings logs to the node service's Docker log stream through `docker/node-entrypoint.sh`.

## Node (WSL2, Windows only)

A Windows workstation that wants host-native Incus inside its WSL2 guest keeps the original setup: `scripts/setup-wsl.sh` installs Go, protoc, mold, clang, `just`, Docker, Postgres, Incus with `qemu` and `ovmf`, the Rust toolchain and Bun in the guest, and builds the Wings fork there. On Linux this path does not apply — the Docker node above is the path.

```console
$ just setup-node-wsl    # wsl -d Ubuntu -- bash scripts/setup-wsl.sh
$ just incus-status-wsl  # start Incus in the guest and print its resources
$ just wings-wsl         # run the guest's Wings binary against the shim
```

`scripts/setup-wsl.sh` is idempotent and writes the same `/etc/pelican/config.yml` with `remote: http://127.0.0.1:8081`. The guest's Wings binary is built from a native copy (`~/src/wings/build/wings`), never from `/mnt/c`, because Go on the Windows filesystem is slow enough to matter for a dependency tree this size.
