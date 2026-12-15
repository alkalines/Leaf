# Design

## Context

`docs/agents/frontend.md` fixes the stack, structure, and route map; `docs/agents/testing.md` fixes the browser E2E flow. The API client is generated from the backend OpenAPI, never hand-written. The repo boundary applies in full: the frontend implements no business rule.

## Goals / Non-Goals

**Goals:**
- All server state through TanStack Query; WebSockets feed live data (charts, console) into the same cache discipline.
- The authenticated area guarded once in the route tree, not per page.
- The browser E2E drives the same flow as the API E2E through the interface.

**Non-Goals:**
- Backend changes; anything the API refuses stays refused.
- noVNC beyond a placeholder for VMs (out of scope per `docs/agents/base.md`).

## Decisions

- **`bun run gen:api` regenerated client** as the only API surface: drift becomes a build error, not a runtime bug.
- **Route guard in `beforeLoad` via `GET /users/me`**: one place decides whether the layout renders; per-page guards were rejected as forgettable.
- **xterm for consoles**, noVNC placeholder for VMs, per `docs/agents/frontend.md`.
- **A shared WebSocket helper in `lib/`** rather than per-component sockets, so reconnection logic exists once.
- **Playwright reusing the `just e2e` stack**: the recipe already brings everything up; the browser suite joins it instead of a parallel harness.

## Risks / Trade-offs

- [Live UI tests are the slowest suite] → Playwright runs only in `just e2e`, never in `just verify`'s fast path; unit-level component tests stay minimal (rules live in the backend).
