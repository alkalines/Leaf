# Environment: Docker toolchain and Docker node

Two things run in Docker on any Linux host or WSL2 guest: the **toolchain** that compiles, lints and tests the backend, and the **node** that hosts Incus, the Wings runtime and the real-provider agent. Only the toolchain is needed to build. On Windows, a WSL2 guest with host-native Incus remains available as a fallback; on Linux the Docker node is the only path.

## Toolchain (Docker)

The backend builds inside `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`. Nothing else is required on the host — no Rust, Go, mold or protoc.

```console
$ just build-toolchain
$ just test
```

`just build-toolchain` builds the image with the host uid/gid, so files written into the checkout by `cargo fmt`, `cargo hakari generate` or `just gen-api` belong to you. The repository is bind-mounted at `/workspace`; `CARGO_HOME` and the target directory live in the `cargo-cache` volume at `/cargo`, which is what makes a second `just test` reuse the dependency build instead of compiling it again.

The image sets `SQLX_OFFLINE=true`. `apalis-postgres` validates its SQL with `query_file!` macros at compile time and ships a `.sqlx` cache; without the flag the macros want a live Postgres, so a clean checkout cannot compile at all. Queries the panel runs are unaffected.

Every recipe that runs cargo does it through `docker compose run`, so the same commands work from a shell, from CI or from an agent: `just fmt`, `just fmt-check`, `just lint`, `just test`, `just hakari`, `just gen-api`, `just migrate` and `just pki-init`. The runtime images are built separately by `just build-images`.

The backend dev stack runs from the panel runtime image (profile `dev`, built by `docker/images.Dockerfile` target `panel`): `leaf-api`, `leaf-agent`, `leaf-worker` and `db-migration` are compiled during the Docker build, and the image carries no Rust toolchain. Three compose services run one binary each: `panel` (the API), `agent` (the mock provider) and `worker` (the job worker); `panel` and `worker` share `./data` at `/data` (PKI, logs, backups, extensions, installer state) and `agent` mounts `./data/pki` at `/data/pki`. `just dev-up` starts the mock stack: it builds the panel image, starts Postgres, issues the development certificates when missing, applies the migrations, reconciles the mock node `agent` at `agent:7171` on the compose network and seeds free port allocations on it, starts the three services, waits for `GET /api/v1/health`, and waits for the worker heartbeat to bring the node online; `just dev-logs` follows them and `just dev-down` stops them.

The real-node dev stack is `just dev-real` (and what `just dev` runs): it builds the panel and node images, starts the node container through `just node-up`, issues the `node-1` certificate, applies migrations, seeds the node `node-1` at `node-1:7171` with free allocations, stops the mock agent, starts `panel` and `worker`, starts the real-provider agent inside the node container when needed, and waits for the worker heartbeat to bring `node-1` online. The panel reaches the node over the compose network alias `node-1`; the node's Incus is the one inside the node container, separate from any host Incus daemon. `just node-webui` adds that Incus as the host's `leaf-node` remote and prints how to open its WebUI with `incus webui leaf-node:` (using `--path /usr/share/incus-ui` when the host has the Incus UI package and the node server does not); `sudo incus webui` opens the host daemon, not the node. The frontend stays on the host: `just web` runs `bun run dev` in `frontend/`, because the Vite dev server talks to your browser.

Cranelift is a compile-speed choice. `backend/.cargo/config.toml` puts the dev profile on Cranelift with line-table debug info and leaves dependency crates on LLVM at `opt-level = 1`; the release profile stays on LLVM. The target volume caches the resulting dependency objects, so later cargo commands reuse them.

If `docker compose` fails with `permission denied while trying to connect to the docker API`, your user is not in the `docker` group. Two ways out:

- **Group membership** (the default path): `sudo usermod -aG docker "$USER"`, then log out and back in. The agent does not run that for you and does not retry with `sudo`.
- **Run Docker through sudo without joining the group**: every recipe and script in this repository reads `LEAF_DOCKER`, the docker client command they use (plain `docker` by default). Set it once per shell and run everything as your normal user:

```console
$ export LEAF_DOCKER='sudo docker'
$ just verify
```

The variable accepts any prefix docker understands; the scripts under `scripts/` read it too, so `just e2e` keeps working. Frontend commands (`bun`, `bunx`) still run as your user — never through sudo, which is also why `sudo just verify` is not the answer: root has no Bun.

Caches are disposable. To reclaim disk or recover from a stale build:

```console
$ docker compose down --volumes
```

## Node (Docker)

The node runs the agent plus the providers: Incus for VMs and containers, the forked Wings for game servers. It is a compose service (`docker-compose.yml`, profile `node`) built from `docker/images.Dockerfile` target `node`: a systemd-enabled Ubuntu 26.04 carrying Incus with `qemu`, `ovmf`, `qemu-system-modules-spice` and `dnsmasq` (disabled as a system unit), a nested Docker daemon for Wings, and the host tools `incusd` needs. The `rust-build` and `wings-build` stages compile `leaf-agent` and Wings during the image build and copy them into `/usr/local/bin`. The image boots systemd as PID 1; a baked `node-init.service` unit does the bring-up on every boot.

```console
$ just node-up          # build the image, start the container, wait for bring-up
$ just node-shell       # a root shell in the container
$ just node-init        # re-run the bring-up in a live container
$ just node-down        # stop the container; Incus state survives
$ just node-clean       # stop the container and drop its state volume
```

`just node-up` is idempotent: a second run leaves the existing `leaf` pool, `incusbr0` network and instances untouched. `just node-clean` drops the `incus-state` volume, so the next `just node-up` starts from an empty Incus.

The container is privileged with the host's cgroup tree (`/sys/fs/cgroup`) and `/lib/modules`, because Incus manages cgroups itself and nested Docker needs the host's kernel modules. That is host coupling, not a security boundary. The node's agent port is published on host loopback as `127.0.0.1:17171`.

VMs need the host's `/dev/kvm`. The container is privileged, so `node-init.sh` creates the `/dev/kvm` device node itself when the host kernel has it and reports the result at bring-up:

```console
=== node-init: virtual machines available (the container reaches the host's /dev/kvm)
```

Without it, bring-up prints `virtual machines UNAVAILABLE` with the reason and continues: containers and game servers work normally. If the nested Docker daemon cannot start — usually a host kernel without the modules nesting needs (`bridge`, `overlay`, `veth`, `iptables`) — bring-up fails naming Docker and that requirement instead of an opaque Incus or systemd error.

| Piece | Where | Notes |
|---|---|---|
| Panel, agent binary, worker | Docker (`panel` image) | compiled in `docker/images.Dockerfile`; `just dev-up` runs them |
| Incus daemon | Docker (`node` service) | containers and VMs, `/dev/kvm` when present |
| Wings fork | Docker (`node` service) | runs as root, needs the nested Docker daemon |
| `wings-shim` | Docker (`node` service) | answers Wings' remote API; served by the agent |
| Incus state | `incus-state` volume | `/var/lib/incus` inside the container |

Two packages are easy to miss and both break Incus:

- `dnsmasq` — without it, creating the bridge fails with `Failed to check dnsmasq version`. The systemd unit must stay **disabled**; Incus spawns its own instance per network.
- `ovmf` — without it, the daemon logs `Unable to run feature checks during QEMU initialization: Unable to locate a UEFI firmware` and refuses to create VMs. Containers still work, so the failure only shows up on the first VM.

`qemu-system-modules-spice` is a third one: the VM starts but QEMU dies with `-spice unix=on... Perhaps you want to install qemu-system-modules-spice`.

## Incus resources

```
pool   leaf     dir driver, /var/lib/incus/disks/leaf
net    incusbr0 10.210.0.1/24, NAT on, IPv6 off
profile default root → leaf, eth0 → incusbr0
```

The `dir` driver is deliberate: `zfs` and `btrfs` need a block device or a kernel module the host kernel may not ship.

Verified working, then deleted:

| Instance | Type | Result |
|---|---|---|
| `images:alpine/3.22` | container | `10.210.0.142`, gateway reachable, HTTPS egress works |
| `images:ubuntu/26.04` | VM | `10.210.0.112` on `enp5s0` |

## Incus and Docker on one host

Docker sets the firewall's `FORWARD` policy to `DROP`, which cuts the network of every Incus instance on the same host. The containerized node has two Docker daemons (the host's and the nested one), so the fix applies host-side and both daemons can impose it. The fix is one rule, applied on the host:

```console
$ sudo iptables -I FORWARD 1 -i incusbr0 -j ACCEPT
$ sudo iptables -I FORWARD 1 -o incusbr0 -j ACCEPT
```

To check it inside the node container, start a container and give it a network:

```console
$ just node-shell
# incus launch images:alpine/3.22 net-probe
# incus exec net-probe -- ping -c 1 1.1.1.1
```

The ping answers when the rules are in place. Persist them the way your distribution does (`iptables-persistent`, a systemd unit, or Docker's own `DOCKER-USER` chain) so a reboot does not undo the fix.

## Wings

The fork is a git submodule at `node/wings`. `docker/images.Dockerfile` compiles it in the `wings-build` stage and copies the binary into the node image at `/usr/local/bin/wings`, so the node image has no Go toolchain at runtime. Clone with submodules or run:

```console
$ git submodule update --init node/wings
$ just node-up
```

Rebuilding the node image with `just node-up` picks up changes to the fork; `node-init.sh` checks the baked binary at bring-up.

`node-init.sh` writes `/etc/pelican/config.yml` with the dev node identity and `remote: http://127.0.0.1:8081`, which is where `wings-shim` listens inside the container (served by the agent). Run Wings inside the node container as root, because Wings writes to `/etc/pelican` and manages Docker:

```console
$ just agent-real      # the real-provider agent and its shim
$ just node-wings      # the fork, in the node container
```

The remote contract the shim must satisfy, captured from the fork's own debug output:

```
GET http://127.0.0.1:8081/api/remote/servers?page=0&per_page=50
Authorization: Bearer <token_id>.<token>
User-Agent: Pelican Wings/v<version> (id:<token_id>)
Accept: application/json
```

The full endpoint list belongs in `crates/node/wings-shim/ENDPOINTS.md`, which the `build-real-providers` change writes. Until the shim exists, Wings boots and then retries this call with backoff, which is the expected state.

## Node (WSL2, Windows only)

A Windows workstation that wants host-native Incus inside its WSL2 guest keeps the original setup: `scripts/setup-wsl.sh` installs Go, protoc, mold, clang, `just`, Docker, Postgres, Incus with `qemu` and `ovmf`, the Rust toolchain and Bun in the guest, and builds the Wings fork there. On Linux this path does not apply — the Docker node above is the path.

```console
$ just setup-node-wsl    # wsl -d Ubuntu -- bash scripts/setup-wsl.sh
$ just incus-status-wsl  # start Incus in the guest and print its resources
$ just wings-wsl         # run the guest's Wings binary against the shim
```

`scripts/setup-wsl.sh` is idempotent and writes the same `/etc/pelican/config.yml` with `remote: http://127.0.0.1:8081`. The guest's Wings binary is built from a native copy (`~/src/wings/build/wings`), never from `/mnt/c`, because Go on the Windows filesystem is slow enough to matter for a dependency tree this size.
