# Design

## Context

`docs/agents/rest-api.md` fixes the route map, conventions, and error format; `docs/agents/architecture.md` fixes `http-core` plus one `http-<resource>` crate per resource; `docs/agents/testing.md` fixes in-memory router tests over fakes. Services come from `build-app-services`.

## Goals / Non-Goals

**Goals:**
- Handlers thin: translate HTTP → service call → DTO, so every rule stays in `app-*`.
- Extractors (`CurrentUser`, `AdminOnly`) are the only way a handler learns who is calling, so authorization cannot be skipped by accident.
- OpenAPI generated from the handlers with `utoipa`, so the document cannot drift from the routes.

**Non-Goals:**
- Frontend work (Phase 9) and E2E suites (Phase 8).
- Job semantics: the worker executes jobs this change's services already define; retry/backoff policy belongs to `bins/worker` and is validated in Phase 8's E2E.

## Decisions

- **`http-core` owns `ApiError` → problem+json** so every crate returns the same error body; a per-crate error type was rejected as drift-prone.
- **Extractors derive identity from the session, never from the body** — the repo boundary; admin-only routes use `AdminOnly` so the 403 is uniform.
- **Rate limit on `POST /sessions` via `tower_governor`**, keyed by client address, because that is the unauthenticated endpoint worth abusing.
- **WebSockets live in `http-servers`/`http-nodes`** (read sub-resources) and proxy the agent streams; the browser talks only to the panel, never to a node.
- **`bins/worker` runs apalis with the job types the services enqueue** and schedules `NodeHeartbeat` every 30s; retries use exponential backoff, so a transient agent failure does not fail the server permanently.
- **`bins/api` `pki` subcommands** call `infra/pki`, so operators never hand-edit certificates.

## Risks / Trade-offs

- [utoipa annotations drift from reality] → a router test asserts every route is in the generated document.
- [Rate limiting behind a proxy keys on the wrong address] → the limit is configuration; the default trusts the immediate peer until deployment work defines trusted proxies.
