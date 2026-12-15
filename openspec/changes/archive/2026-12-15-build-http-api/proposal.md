# Proposal

## Why

The use cases exist as services but nothing exposes them; the panel needs its REST API, its two binaries, and its real-time channels. This is Phase 7 of the build-out described in `docs/agents/base.md`.

## What Changes

- `http-*` crates per `docs/agents/rest-api.md`: core (state, `CurrentUser`/`AdminOnly` extractors, problem+json errors, pagination, OpenAPI base) plus sessions, users, nodes (with allocations), and servers (with power actions, stats and console WebSockets).
- `bins/api`: session middleware, CORS, tracing, compression, timeout, rate limiting on `POST /sessions`, the OpenAPI document, and `pki` subcommands.
- `bins/worker`: executes the `ProvisionServer`, `DeleteServer`, and `PowerAction` jobs with retry and backoff, and schedules `NodeHeartbeat` every 30 seconds.

## Capabilities

### New Capabilities
- `sessions`: the HTTP face of authentication — session create/current/delete, and the error responses that do not leak why a login failed.
- `users`: the HTTP face of user administration — self-service and admin management of accounts, password and 2FA endpoints.
- `nodes`: the HTTP face of node administration, including allocations and node stats streaming.
- `console`: the bidirectional WebSocket that relays an instance's console to the browser.
- `http-api`: cross-cutting HTTP guarantees — the error format, pagination, rate limit, authorization enforcement, and the published OpenAPI.

### Modified Capabilities

(none — no main specs exist yet)

## Impact

`backend/crates/http/*`, `bins/api`, `bins/worker`. The frontend (Phase 9) and the E2E suites (Phase 8) consume this API; `just api` and `just worker` become real.
