# Node environment (WSL2)

The panel talks to nodes over gRPC. A node runs the agent plus the providers:
Incus for VMs and containers, the forked Wings for game servers. This document
is the setup that makes a node work on a Windows workstation through WSL2.

## Host layout

| Piece | Where | Notes |
|---|---|---|
| Panel, agent, worker | Windows or WSL | plain cargo binaries |
| Incus daemon | WSL Ubuntu | containers and VMs, `/dev/kvm` passthrough |
| Wings fork | WSL Ubuntu | needs Docker and root |
| `wings-shim` | WSL Ubuntu | answers Wings' remote API; panel replacement |

WSL2 gives the guest a real kernel with systemd, cgroup v2 and `/dev/kvm`, so
Incus runs both containers and virtual machines. Windows itself cannot host
Incus, which is why the node lives in the guest.

## What the setup script installs

`scripts/setup-wsl.sh` (run inside WSL, from the repository root) installs:

| Tool | Version | Why |
|---|---|---|
| Go | 1.27.4 from go.dev | Wings requires 1.27.4; the apt package is 1.26 |
| protoc | 3.21 | tonic codegen for `proto` |
| mold, clang | apt | linker configured in `backend/.cargo/config.toml` |
| just | apt | recipe runner |
| docker.io + compose | apt | Wings game servers |
| postgresql 18 | apt | panel database |
| incus + qemu + ovmf | apt | VMs and containers |
| dnsmasq | apt | Incus DHCP for the bridge |
| Rust nightly | rustup | `rustc-codegen-cranelift`, `rust-src`, `rustfmt`, `clippy` |
| Bun | bun.sh | frontend |

Two packages are easy to miss and both break Incus:

- `dnsmasq` — without it, creating the bridge fails with
  `Failed to check dnsmasq version`. The systemd unit must stay **disabled**;
  Incus spawns its own instance per network.
- `ovmf` — without it, the daemon logs
  `Unable to run feature checks during QEMU initialization: Unable to locate a
  UEFI firmware` and refuses to create VMs. Containers still work, so the
  failure only shows up on the first VM.

`qemu-system-modules-spice` is a third one: the VM starts but QEMU dies with
`-spice unix=on... Perhaps you want to install qemu-system-modules-spice`.

## Incus resources

```
pool   leaf     dir driver, /var/lib/incus/disks/leaf
net    incusbr0 10.210.0.1/24, NAT on, IPv6 off
profile default root → leaf, eth0 → incusbr0
```

The `dir` driver is deliberate: `zfs` and `btrfs` need a block device or a
kernel module the WSL kernel does not ship.

Verified working, then deleted:

| Instance | Type | Result |
|---|---|---|
| `images:alpine/3.22` | container | `10.210.0.142`, gateway reachable, HTTPS egress works |
| `images:ubuntu/26.04` | VM | `10.210.0.112` on `enp5s0` |

## Wings

The fork is a git submodule at `node/wings`. Build it inside the guest from a
native copy, never from `/mnt/c`:

```bash
rsync -a --exclude .git /mnt/c/.../node/wings/ ~/src/wings/
cd ~/src/wings && go build -o build/wings ./wings.go
```

`~/src/wings/build/wings` is 61 MB. Go on `/mnt/c` is slow enough to matter
for a dependency tree this size.

`scripts/setup-wsl.sh` writes `/etc/pelican/config.yml` with the dev node
identity and `remote: http://127.0.0.1:8081`, which is where `wings-shim`
listens. Start it as root (`sudo`), because Wings writes to `/etc/pelican` and
manages Docker.

The remote contract the shim must satisfy, captured from the fork's own debug
output:

```
GET http://127.0.0.1:8081/api/remote/servers?page=0&per_page=50
Authorization: Bearer <token_id>.<token>
User-Agent: Pelican Wings/v<version> (id:<token_id>)
Accept: application/json
```

The full endpoint list belongs in `crates/node/wings-shim/ENDPOINTS.md`, which
the `build-real-providers` change writes. Until the shim exists, Wings boots and then retries this call
with backoff, which is the expected state.

## Re-running

The setup script is idempotent. It skips any tool already at the right version
and only preseedes Incus when the storage pool is missing.

```bash
wsl -d Ubuntu -- bash scripts/setup-wsl.sh
```
