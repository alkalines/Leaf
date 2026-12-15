# Proposal

## Why

The API is usable only through a terminal; users need the web interface, and the browser flow needs its own proof. This is Phase 9 of the build-out described in `docs/agents/base.md`.

## What Changes

- Generated API client + authenticated layout + guard.
- Screens per `docs/agents/frontend.md`: login and registration; servers list, creation, detail (power + charts + console); account (password and 2FA); admin (nodes and users).
- Playwright browser tests entering `just e2e`.

## Capabilities

### New Capabilities
- `sessions`: login and registration screens over the session endpoints.
- `users`: account self-service screens (password, 2FA) and admin user management.
- `nodes`: admin node management screens.
- `servers`: server list, creation, and detail with live stats.
- `console`: the in-browser terminal attached to a server.

### Modified Capabilities

(none — no main specs exist yet)

## Impact

`frontend/` (routes, features, components), `frontend/e2e/` (Playwright). All business rules stay in the backend; the frontend renders and calls.
