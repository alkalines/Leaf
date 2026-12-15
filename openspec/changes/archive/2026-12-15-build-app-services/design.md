# Design

## Context

`docs/agents/base.md` Phase 6; `docs/agents/architecture.md` fixes the service pattern (one struct per context, ports injected in `new`). All ports and adapters now exist: repositories (`build-persistence`), gateway pool and crypto (`build-panel-infrastructure`), job queue. Per `docs/agents/testing.md`, every use case is tested over fakes here; HTTP and E2E come later.

## Goals / Non-Goals

**Goals:**
- All business rules live in these services: HTTP handlers and the worker only translate and call.
- Authorization decisions (owner or admin) made once per use case, derived from the calling identity, never from client-supplied owner ids.
- Provisioning written as an idempotent job handler so the worker (Phase 7) can execute it with retries.

**Non-Goals:**
- Transport: no HTTP, no JSON, no WebSockets in this change.
- The 30s heartbeat timer: `NodeHeartbeat` is defined here but scheduled by the worker (Phase 7).

## Decisions

- **One service per context** (`AuthService`, `NodeService`, `ServerService`, `ProvisioningService`) rather than one facade: each holds only the ports it needs, keeping constructor signatures honest about dependencies.
- **Authorization inside the service, not the handler**: a `CurrentUser`-shaped argument (id + admin flag) is the service input; HTTP extractors (Phase 7) only produce it. Alternative rejected — checking in handlers — would let any new caller skip the check.
- **Provisioning as a state-driven handler**: the job carries the server id; the handler re-reads the server, calls the gateway, and applies the state machine, so a retry after a crash resumes from stored state instead of half-remembered locals.
- **Node liveness as a computed status on read** (online/offline derived from last-seen against a threshold, with the threshold injected via `Clock`), so no background task is needed to mark nodes offline.
- **A taken email is a conflict, not a validation error**, surfaced to the user as "already registered" — the same fact Phase 2's persistence requirement guarantees.

## Risks / Trade-offs

- [Fake-based tests miss integration issues] → the same use cases are exercised end-to-end by `add-api-e2e` and the browser suite; this change's tests pin the rules, not the wiring.
- [Liveness threshold picked blind] → it starts at a conservative value and is configuration, not code; tuning lands with real deployments.
