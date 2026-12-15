# Proposal

## Why

The mock provider proves the panel but hosts nothing; the product needs Incus for containers and the Wings fork for game servers. This is Phase 10 of the build-out described in `docs/agents/base.md`.

## What Changes

- `provider-incus`: the `InstanceProvider` adapter for containers over the Incus API (status, power, create with operation waits, delete).
- `wings-shim` `ENDPOINTS.md`: the remote API contract captured from the Wings fork.
- `wings-shim` + `provider-wings`: the minimum for Wings to boot and a game server to be created and managed.

## Capabilities

### New Capabilities
- `agent-protocol`: the agent serves the protocol with real providers — Incus containers and Wings game servers — not only the mock.

### Modified Capabilities

(none — `agent-protocol` has no main spec yet; this delta extends it)

## Impact

`backend/crates/node/provider-incus`, `node/provider-wings`, `node/wings-shim`, `bins/agent` (registration), and the `wings` remote in the fork's configuration. `just agent-real` becomes real.
