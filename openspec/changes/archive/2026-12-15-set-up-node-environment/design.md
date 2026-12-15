# Design

## Context

`docs/agents/environment.md` records the setup and the failures it avoids. The node lives in WSL2 because Windows cannot host Incus.

## Goals / Non-Goals

**Goals:**
- One idempotent script brings a fresh WSL guest to a working node.
- Every package that silently breaks Incus is installed (dnsmasq, ovmf, qemu-system-modules-spice).

**Non-Goals:**
- Production deployment or multi-host provisioning.

## Decisions

- **`dir` storage driver for Incus**: zfs and btrfs need a block device or kernel module the WSL kernel lacks.
- **Official Go tarball**: apt ships 1.26, Wings needs 1.27.4.
- **Build Wings from a native copy in `~/src/wings`**, not `/mnt/c`, because Go on the Windows filesystem is too slow.
- **systemd `dnsmasq` stays disabled**; Incus starts its own per network.

## Risks / Trade-offs

- [Script drifts from the runbook] → the runbook links to the script and states only what the script cannot express (why each package matters).
