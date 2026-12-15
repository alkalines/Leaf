# Environment: Docker toolchain, WSL2 node

Two machines in one repository: the **toolchain** that compiles, lints and tests the backend runs in Docker on any host, and the **node** that hosts Incus and the Wings runtime runs in a WSL2 guest on a Windows workstation. Only the first one is needed to build.

## Toolchain (Docker)

The backend builds inside `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`. Nothing else is required on the host — no Rust, Go, mold or protoc.

```console
$ just build-toolchain
$ just test
```

`just build-toolchain` builds the image with the host uid/gid, so files written into the checkout by `cargo fmt`, `cargo hakari generate` or `just gen-api` belong to you. The repository is bind-mounted at `/workspace`; `CARGO_HOME` and the target directory live in the `cargo-cache` volume at `/cargo`, which is what makes a second `just test` reuse the dependency build instead of compiling it again.

The image sets `SQLX_OFFLINE=true`. `apalis-postgres` validates its SQL with `query_file!` macros at compile time and ships a `.sqlx` cache; without the flag the macros want a live Postgres, so a clean checkout cannot compile at all. Queries the panel runs are unaffected.

Every recipe that runs cargo does it through `docker compose run`, so the same commands work from a shell, from CI or from an agent: `just fmt`, `just fmt-check`, `just lint`, `just test`, `just hakari`, `just gen-api`, `just migrate`, `just api`, `just worker`, `just agent`.

`just gen-api` needs two things beyond the Rust side: `bins/api` answers `leaf-api openapi` with the document on stdout, and the frontend pins `typescript@~6.0.3` because `@hey-api/openapi-ts` imports the compiler API, which `typescript@7` no longer ships.

The frontend stays on the host: `just web` runs `bun run dev` in `frontend/`, because the Vite dev server talks to your browser.

Cranelift is a compile-speed choice. `backend/.cargo/config.toml` puts the dev profile on Cranelift with line-table debug info and leaves dependency crates on LLVM at `opt-level = 1`; the release profile stays on LLVM. The target volume caches the resulting dependency objects, which is why the first build is slow and later ones are not.

If `docker compose` fails with `permission denied while trying to connect to the docker API`, your user is not in the `docker` group:

```console
$ sudo usermod -aG docker "$USER"
```

Log out and back in afterwards. The agent does not run that for you and does not retry with `sudo`.

Caches are disposable. To reclaim disk or recover from a stale build:

```console
$ docker compose down --volumes
```

## Node (WSL2)

The node runs the agent plus the providers: Incus for VMs and containers, the forked Wings for game servers. WSL2 gives the guest a real kernel with systemd, cgroup v2 and `/dev/kvm`, so Incus runs both containers and virtual machines; Windows itself cannot host Incus, which is why the node lives in the guest.

| Piece | Where | Notes |
|---|---|---|
| Panel, agent, worker | Docker (toolchain) | cargo commands through `just` |
| Incus daemon | WSL Ubuntu | containers and VMs, `/dev/kvm` passthrough |
| Wings fork | WSL Ubuntu | needs Docker and root |
| `wings-shim` | WSL Ubuntu | answers Wings' remote API; panel replacement |

`scripts/setup-wsl.sh` prepares that guest. It is idempotent and only needed for the node half of the system:

```console
$ wsl -d Ubuntu -- bash scripts/setup-wsl.sh
```

It installs Go 1.27.4, protoc, mold, clang, `just`, Docker, Postgres, Incus with `qemu` and `ovmf`, the Rust toolchain and Bun for the guest's own use, and builds the Wings fork. The guest's Rust and Go are no longer needed to compile the backend; Docker covers that.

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

The `dir` driver is deliberate: `zfs` and `btrfs` need a block device or a kernel module the WSL kernel does not ship.

Verified working, then deleted:

| Instance | Type | Result |
|---|---|---|
| `images:alpine/3.22` | container | `10.210.0.142`, gateway reachable, HTTPS egress works |
| `images:ubuntu/26.04` | VM | `10.210.0.112` on `enp5s0` |

## Wings

The fork is a git submodule at `node/wings`. `just wings-build` compiles it in Docker with a warm Go cache and writes the binary into the `wings-out` volume; it proves the fork builds without needing Go on the host:

```console
$ git submodule update --init node/wings
$ just wings-build
```

The Wings the node actually runs is built inside the guest from a native copy, never from `/mnt/c`, because Go on the Windows filesystem is slow enough to matter for a dependency tree this size:

```bash
rsync -a --exclude .git /mnt/c/.../node/wings/ ~/src/wings/
cd ~/src/wings && go build -o build/wings ./wings.go
```

`~/src/wings/build/wings` is 61 MB.

`scripts/setup-wsl.sh` writes `/etc/pelican/config.yml` with the dev node identity and `remote: http://127.0.0.1:8081`, which is where `wings-shim` listens. Start it as root (`sudo`), because Wings writes to `/etc/pelican` and manages Docker.

The remote contract the shim must satisfy, captured from the fork's own debug output:

```
GET http://127.0.0.1:8081/api/remote/servers?page=0&per_page=50
Authorization: Bearer <token_id>.<token>
User-Agent: Pelican Wings/v<version> (id:<token_id>)
Accept: application/json
```

The full endpoint list belongs in `crates/node/wings-shim/ENDPOINTS.md`, which the `build-real-providers` change writes. Until the shim exists, Wings boots and then retries this call with backoff, which is the expected state.
