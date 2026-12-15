# Proposal

## Why

With ports, adapters, and infrastructure in place, the panel needs its use cases: authentication, node administration, and server provisioning. This is Phase 6 of the build-out described in `docs/agents/base.md`.

## What Changes

- `app-auth`: registration, login, logout, password change, and 2FA activation/deactivation over the ports.
- `app-nodes`: node administration and the heartbeat handling that keeps node status and last-seen fresh.
- `app-servers`: server lifecycle use cases, including the `ProvisioningService` that drives a server from creation to running through the job queue and the node gateway.

## Capabilities

### New Capabilities
- `sessions`: authentication — registration, login, logout, and 2FA.
- `nodes`: administration of nodes and their liveness bookkeeping.
- `provisioning`: the asynchronous path that takes a server from requested to running (or failed), and its deletion counterpart.
- `servers`: server lifecycle use cases built on the domain rules.

### Modified Capabilities

(none — no main specs exist yet)

## Impact

`backend/crates/app/app-auth`, `app-nodes`, `app-servers`. Tested over fakes per `docs/agents/testing.md`; HTTP (Phase 7) and the worker (Phase 7) call into these services.
