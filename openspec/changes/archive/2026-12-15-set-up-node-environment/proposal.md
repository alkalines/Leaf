# Proposal

## Why

Incus, Docker, and the Wings fork need a Linux kernel with systemd and KVM, which a Windows workstation only provides through WSL2; the node must be reachable and reproducible for every later phase. This is the environment setup in `docs/agents/environment.md`, and it is already done.

## What Changes

- `scripts/setup-wsl.sh`: idempotent installation of Go, protoc, mold, clang, just, Docker, Postgres, Bun, Rust nightly, and Incus with `qemu` and `ovmf`.
- Incus resources: `leaf` pool (dir driver), `incusbr0` network, default profile.
- Wings fork built in the guest with a dev `config.yml` pointing at `wings-shim`.
- `docs/agents/environment.md`: the runbook.

## Capabilities

### New Capabilities

(none — this change is environment setup; it delivers no product behavior)

### Modified Capabilities

(none)

## Impact

The WSL2 guest only. The panel and agent binaries build and format there; nothing in the repository's behavior changes.
