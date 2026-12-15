# Design

## Context

`docs/agents/node.md` fixes both integrations: Incus through the unix socket with operations waited on; Wings through its fork, whose `remote` package must be answered by `wings-shim`. `docs/agents/environment.md` records the WSL2 setup where Incus and Wings run.

## Goals / Non-Goals

**Goals:**
- Both providers pass the shared `InstanceProvider` contract suite, so the agent's behavior is uniform across mock, Incus, and Wings.
- `incus-client` encapsulated inside `IncusApi` and the Wings HTTP/WS calls inside `WingsClient`: the rest of each crate knows only its own client struct.
- `ENDPOINTS.md` in `wings-shim` as the captured, versioned truth of the fork's remote calls, written before the shim.

**Non-Goals:**
- VMs on Incus and a working noVNC (out of scope per `docs/agents/base.md`).
- Changes to the Wings fork beyond pointing the remote at the shim.
- Panel-side changes: the panel already speaks to the agent through the protocol.

## Decisions

- **Capture-first for Wings**: write `ENDPOINTS.md` from the fork's debug output (the token-authenticated `GET /api/remote/servers` call in `docs/agents/environment.md`), then implement the shim against it. Alternative rejected — reading the Go source only — risks missing header and retry details the wire shows.
- **Incus writes are operation-waits**: create/delete/power poll `/1.0/operations/{id}/wait` and forward progress, matching the protocol's progress stream.
- **The shim answers from agent-given data**: the panel pushes the server configuration over gRPC; the shim stores and serves it. It never talks to the panel's database.
- **Provider registration in `bins/agent` from config** (`just agent-real`), so mock and real are the same binary with different configuration, per the architecture's registry pattern.

## Risks / Trade-offs

- [Incus and Docker fight over the firewall] → the fix and the manual test belong to the README (`write-project-readme`), with a pointer from `docs/agents/node.md`.
- [The fork's remote surface is larger than the shim's first cut] → `ENDPOINTS.md` lists every endpoint; unimplemented ones answer deliberately (404/empty), and each one the fork actually needs is implemented in this change.
