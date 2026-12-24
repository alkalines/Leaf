# Environment: Docker toolchain and Docker node

Three things live outside the panel: the **toolchain** that compiles, lints and tests the backend, the **host services** (Incus and Docker) that supply virtualization and containers, and the **node container** that runs the agent, which renders the Wings configuration and supervises Wings. Only the toolchain is needed to build. On Windows, a WSL2 guest with host-native Incus remains available as a fallback; on Linux the Docker node is the path.

## Toolchain (Docker)

The backend builds inside `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest`, `cargo-hakari`, `cargo-watch` and sccache 0.19.0. Nothing else is required on the host — no Rust, Go, mold or protoc.

```console
$ just build-toolchain
$ just test
```

`just build-toolchain` builds the image with the host uid/gid, so files written into the checkout by `cargo fmt`, `cargo hakari generate` or `just gen-api` belong to you. The repository is bind-mounted at `/workspace`; `CARGO_HOME` and the target directory live in the `cargo-cache` volume at `/cargo`. The shared sccache cache lives on the host at `~/.cache/leaf-sccache` and is bind-mounted at the same absolute path in the container, so host-native Cargo builds and the toolchain container share one cache and one sccache server. The cache is capped at 10 GiB and incremental compilation is disabled, so Cargo does not create `target/*/incremental` directories.

The image sets `SQLX_OFFLINE=true`. `apalis-postgres` validates its SQL with `query_file!` macros at compile time and ships a `.sqlx` cache; without the flag the macros want a live Postgres, so a clean checkout cannot compile at all. Queries the panel runs are unaffected.

Every recipe that runs cargo does it through `docker compose --profile tools run`, so the same commands work from a shell, from CI or from an agent: `just fmt`, `just fmt-check`, `just lint`, `just test`, `just hakari`, `just gen-api`, `just migrate` and `just pki-init`. The toolchain service lives behind the `tools` profile so `docker compose --profile watch up` starts only the dev services. The runtime images are built separately by `just build-images`.

## Build caches

Cargo target directories and the sccache cache are bounded build storage. The toolchain container keeps `/cargo/target` under 15 GiB and prunes artifacts older than 14 days before a `just` cargo command runs (at most once per hour). The release image build uses a scratch target directory removed before the build layer finishes and a 4 GiB sccache cache mount, so the Docker builder does not keep an unbounded target tree. Host-native Cargo builds go through `backend/.cargo/sccache-wrapper.sh` and need sccache 0.19.0 to share the server with the container; if sccache is not installed or `SCCACHE_DISABLE=1` is set, the wrapper runs rustc directly.

```console
$ just cache-inspect          # host, container, sccache and Docker builder cache sizes
$ just cache-prune            # prune obsolete artifacts in host and container target dirs
$ just cache-clean            # remove target dirs and the shared sccache cache
$ just cache-clean-builder    # prune the Docker builder cache for every project on the host
```

`just cache-clean` keeps the `cargo-cache` volume, `/cargo/registry`, `/cargo/git` and all application data. `just cache-clean-builder` affects every Docker project on the host and never removes volumes or application data. Set `LEAF_SCCACHE_DIR` to an absolute path to move the shared cache directory; the compose mount and host wrapper both read it. With `LEAF_DOCKER='sudo docker'`, compose resolves the default cache path under the invoking user's home rather than `/root`, so the container's dev user can write it.

### Migrating the existing cache

The first checkout after this change still has the old unbounded artifacts: the `cargo-cache` volume's `target/debug/incremental` and `target/debug/build` directories, plus any host `backend/target`. The `cargo-cache` volume itself is preserved so the Cargo registry does not need to be downloaded again.

1. Stop the dev stack and make sure no `just` build is running.
2. Rebuild the toolchain image with the sccache install: `just build-toolchain`.
3. Remove the old artifacts while keeping the volume and registry: `just cache-clean`. This runs `cargo clean` inside the toolchain container (clearing `/cargo/target` and keeping `/cargo/registry`), removes `backend/target`, and removes `~/.cache/leaf-sccache`. To clear only the container target tree, run `docker compose --profile tools run --rm -T --no-deps backend cargo clean`.
4. Optionally inspect and prune the Docker builder cache with `just cache-inspect` and `just cache-clean-builder`.
5. Optionally remove the legacy host cache at `~/.cache/sccache` if no other project uses it: stop its server with `SCCACHE_DIR="$HOME/.cache/sccache" sccache --stop-server`, then remove the directory. Leaf does not use it.
6. Run `just test` once to repopulate the bounded caches, then run `just cache-inspect` to confirm the sizes. The existing `alkalines-leaf_cargo-cache` Docker volume is not deleted by any recipe; remove it manually only if you also want to discard `/cargo/registry` and `/cargo/git`.

## Dev stack

`just dev` starts one attached Docker Compose stack with the `watch` profile: Postgres, the one-shot `prep` service (migrations and `pki init`), the live-reloading `api` and `worker` services, and the Vite `web` service. Compose prefixes every service's log stream with its service name, and Ctrl-C stops the stack. The API and worker run from the bind-mounted working tree inside the `backend` toolchain image under `cargo watch`, reusing the `cargo-cache` target volume and the shared sccache cache; editing backend source recompiles only the changed crates and restarts the affected service without rebuilding a Docker image. The `web` service runs Bun/Vite in a container, publishes `127.0.0.1:5173`, and proxies `/api` to the `api` service through `VITE_API_PROXY_TARGET`. `just dev` builds `leaf-backend:dev` only when the image is missing.

The node container is optional in `just dev`: it joins the stack only when `data/node-config.yml` and the host Incus and Docker sockets exist. On a first boot without `data/node-config.yml`, `just dev` starts Postgres, `prep`, `api`, `worker`, and `web`, and prints how to create the node and save the file; when a host socket is missing it prints the host setup command. The rest of the stack keeps running in both cases.

- `just dev` starts the live-reload stack (Postgres, migrations/certificates, API, worker, web) and includes the node when its configuration and host sockets exist.
- `just node-up` builds the node image and starts the real-provider node after `data/node-config.yml` exists; it reports a missing file or host socket and fails fast.
- `just dev-up` starts the mock stack from the prebuilt `panel` image (profile `dev`): Postgres and the panel running both API and worker, with no nodes, IP groups, storage pools, or allocations configured.
- `just agent-up` starts the mock agent after `data/agent-config.yml` exists.
- `just dev-logs` follows every enabled profile's logs; `just dev-down` stops every enabled service and leaves the database, certificates, and images in place.

`just dev` and `just dev-up` issue the panel's development CA, client certificate, and `panel-identity.json` when missing and apply migrations, but they seed nothing. The administrator registers a node in the panel, opens the node's detail screen, and uses **Copy config** or **Download config** in the **Node configuration file** card: save it to `data/agent-config.yml` for the mock agent or `data/node-config.yml` for the real node, then run `just agent-up` or `just node-up`. The panel maps `node`, `node-1`, `agent`, and `host.docker.internal` to the host gateway so host-network node agents are reachable.

### Key storage and rollout

- The panel identity is `data/pki/panel-identity.json` (or `PKI_DIR/panel-identity.json`), readable and writable only by the panel user (`0600`). Both `leaf-api` and `leaf-worker` mount the same `PKI_DIR`; a deployment that shares the database but not the PKI directory cannot authenticate nodes. On startup, an existing CA without an identity is a migration error, never a silent replacement. Running `leaf-api pki init` explicitly creates the missing identity and panel client certificate while preserving the existing CA.
- Each node identity is `system.pki_dir/identity.json` (`0600`) with its panel-signed `node-binding.json`, TLS keypair, and CA under the same directory. Back up the node identity with its certificate; deleting it forces re-enrollment with the current node token.
- Roll out in order: upgrade the panel API and worker together so both load the panel identity, run migrations, re-enroll each node (the agent replaces a missing binding on startup), then upgrade agents. Nodes without an active registered identity are refused on node-facing routes until enrollment completes. Rotating the panel identity invalidates every pinned fingerprint and requires re-enrolling every node.

`just user create|edit|delete|admin …` runs `leaf-api user …` against the dev database: inside the running `api` container when the live-reload stack is up, or inside the running `panel` container when the mock stack is up. It does not invoke Cargo; rebuild the panel image with `just build-panel` after changing the backend CLI for the mock stack, and let `just dev`'s watcher rebuild the debug binary for the live-reload stack.

## Host services (Incus and Docker)

Incus runs on the host, not inside the node container, so the virtualization stack follows the distribution's kernel, KVM and packages. `scripts/setup-host.sh` installs Incus for Debian/Ubuntu, Arch and Fedora, enables `incus.socket` and `incus`, creates the `leaf` dir pool, the `incusbr0` network and the default profile, publishes the Incus HTTPS API on `:8443`, and makes the host root shared (`mount --make-rshared /`) so the node container's `/host` mount receives new filesystems.

```console
$ sudo bash scripts/setup-host.sh   # or: just node-init
```

`just node-up` checks for `/var/lib/incus/unix.socket`, `/var/run/docker.sock` and `data/node-config.yml` before starting the container, and prints the command to run when a socket or configuration file is missing. Docker must be running on the host for Wings.

## Node (Docker)

The node is a compose service (`docker-compose.yml`, profile `node`) built from `docker/images.Dockerfile` target `node`: a minimal Debian runtime carrying `leaf-agent`, the forked Wings binary, `nft` and `iproute2`, and the static Docker CLI. It carries no Incus daemon, QEMU, systemd or nested Docker daemon.

The container runs with host networking, drops every capability and adds back `DAC_OVERRIDE` (so it can write the host-owned `./data` mount for PKI and firewall state), `NET_ADMIN`, and `NET_RAW` (so the node firewall can manage the host's nftables table). It mounts the host root once at `/host` with recursive slave propagation (`/:/host:rslave`), plus `./data:/data` for the PKI and firewall state. The host Incus socket and Docker socket are reached through that mount (`INCUS_SOCKET=/host/var/lib/incus/unix.socket`, `DOCKER_HOST=unix:///host/var/run/docker.sock`). For each allowed storage parent the node configuration declares, the agent links `<parent> -> /host/<parent>` inside the container, so host paths work verbatim and a filesystem mounted under a declared parent appears without editing compose. `docker/node-entrypoint.sh` starts only `leaf-agent`; the agent renders `/etc/pelican/config.yml` from the node configuration the panel pushes and starts and supervises Wings as a child process. Both inherit stdout/stderr so `docker compose logs node` shows them, and a stop signal stops both.

The node's browser-facing data port listens on `7172`. In direct mode the agent serves TLS with the configured certificate and the container publishes the port with `docker-compose.node-direct.yml` (`LEAF_NODE_DIRECT=1 just node-up` or `just node-direct`). In external mode the agent listens on loopback behind a terminator or tunnel and the container publishes no port.

```console
$ just node-up          # check host sockets, build the image, start the container
$ just node-shell       # a root shell in the container
$ just node-init        # run scripts/setup-host.sh on the host (needs sudo)
$ just node-down        # stop the container; host Incus state survives
$ just node-clean       # remove the container; host Incus state survives
$ just node-webui       # configure the host Incus WebUI
$ just agent-real       # report whether the node agent is running
$ just node-wings       # follow the node container's logs
```

Wings listens on `127.0.0.1:8082` inside the host network namespace, its shim on `127.0.0.1:8081`, its SFTP server on `127.0.0.1:2022`, and the agent on `0.0.0.0:7171`. The agent renders `/etc/pelican/config.yml` from the node configuration the panel pushes, with those ports and the shared `leaf-wings0` install network.

The node image has no `/dev/kvm` dependency: VMs run in the host Incus daemon and use the host's KVM. When the host exposes no usable KVM, creating a VM fails on Incus while containers and game servers keep working.

| Piece | Where | Notes |
|---|---|---|
| Panel API, worker, agent binary | Docker | `just dev` runs live-reload debug binaries in the toolchain image; `just dev-up` runs the prebuilt `panel` image |
| Incus daemon | Host | containers and VMs, host KVM, per-instance bridges |
| Docker daemon | Host | Wings containers, per-container bridges |
| Wings fork | Docker (`node` service) | runs as root, talks to the host Docker socket |
| `wings-shim` | Docker (`node` service) | answers Wings' remote API; served by the agent |
| `nft` node firewall | Docker (`node` service) | manages the host's nftables table over host networking |
| Incus state | Host `/var/lib/incus` | not a container volume |

## Per-instance networking and firewall

Every instance gets a dedicated private `/24`: VMs use `10.100.0.0/16`, Incus containers `10.101.0.0/16`, and game containers `10.102.0.0/16`, derived from the instance kind and provider id. The gateway is `.1` and the instance address is `.2`. Incus instances attach to a per-instance bridge with `ipv4.nat=false`; Pelican containers attach to a per-container Docker bridge with a fixed subnet and gateway. Public addresses never appear on instance interfaces.

The node firewall renders one `table inet leaf` and applies it atomically with `nft -f -`. It DNATs allowed ports from the instance public address to its private address, SNATs egress to the public address, accepts established and outbound traffic, drops unlisted inbound traffic for enabled instances, and passes everything for bypassed instances. Firewall state persists at `/data/firewall-state.json`. When `nft` is missing or unusable the agent reports the instance firewall unavailable and keeps other operations working.

The UPnP IGD responder is enabled by default in the node container (`AGENT_UPNP_ENABLED=true`). It listens on SSDP `0.0.0.0:1900` and HTTP `0.0.0.0:8089`, accepts mappings only from instance private addresses, scopes them to that instance's public address, clamps leases to `AGENT_UPNP_MAX_TTL_SECONDS`, and removes expired mappings. Set `LEAF_UPNP_LOCATION_HOST` to the node address instances can reach, and `LEAF_FIREWALL_UPLINK` to the egress interface when it is not `eth0`.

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

The full endpoint list belongs in `crates/node/wings-shim/ENDPOINTS.md`. Wings logs to the node container's Docker log stream through the agent's supervisor.

## Node (WSL2, Windows only)

A Windows workstation that wants host-native Incus inside its WSL2 guest keeps the original setup: `scripts/setup-wsl.sh` installs Go, protoc, mold, clang, `just`, Docker, Postgres, Incus with `qemu` and `ovmf`, the Rust toolchain and Bun in the guest, and builds the Wings fork there. On Linux this path does not apply — the Docker node above is the path.

```console
$ just setup-node-wsl    # wsl -d Ubuntu -- bash scripts/setup-wsl.sh
$ just incus-status-wsl  # start Incus in the guest and print its resources
$ just wings-wsl         # run the guest's Wings binary against the shim
```

`scripts/setup-wsl.sh` is idempotent and writes the same `/etc/pelican/config.yml` with `remote: http://127.0.0.1:8081`. The guest's Wings binary is built from a native copy (`~/src/wings/build/wings`), never from `/mnt/c`, because Go on the Windows filesystem is slow enough to matter for a dependency tree this size.
