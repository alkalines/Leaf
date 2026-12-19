# REST API

Resources are plural nouns; the action is the HTTP method. Actions that are not CRUD become a **sub-resource**, created with `POST` (`POST /servers/{id}/power-actions`); login is session creation (`POST /sessions`).

## Methods

| Method | Use | Success |
|---|---|---|
| `GET /resources` | list | `200` |
| `GET /resources/{id}` | fetch one | `200` |
| `POST /resources` | create | `201` + `Location` + body; `202` if asynchronous |
| `PUT /resources/{id}` | full replace (idempotent) | `200` |
| `PATCH /resources/{id}` | partial change | `200` |
| `DELETE /resources/{id}` | remove (idempotent) | `204`; `202` if asynchronous |

## Format

- `/api/v1` prefix. Lowercase, plural, `kebab-case` URLs. UUID v7 ids in the path. Alias `me` for the logged-in user.
- At most 1 level of nesting (`/nodes/{id}/allocations`); beyond that, use the resource directly with a filter.
- Lists: `?page=1&per_page=25` (max 200), filter by field (`?status=running`), sorting `?sort=-created_at,name`. Response `{ "data": [...], "meta": { "page", "per_page", "total" } }`. Structured advanced search uses one URL-encoded JSON `filter` query parameter carrying `{ "combinator": "and" | "or", "rules": [{ "field", "op", "value" }] }`; each endpoint validates the field/operator allowlist, parses values to its domain types, rejects unknown fields or operators with `422`, and applies filters only inside the caller's existing permission and visibility scope. Single item: the object directly.
- `snake_case` JSON, RFC 3339 UTC dates.
- Errors in RFC 9457 (`application/problem+json`): `{ type, title, status, detail, errors: { field: [msgs] } }`. Codes: `400` malformed, `401` not logged in, `403` no permission, `404` nonexistent or invisible to the user, `409` conflict or invalid transition, `422` validation, `429` rate limit.
- A long operation returns `202` with the resource in an intermediate status; the client follows up via `GET` or WebSocket.
- WebSockets are read sub-resources: `/servers/{id}/stats/stream`, `/servers/{id}/console`.
- Every endpoint documented in OpenAPI (`utoipa`), with all response codes.

## Route map (`/api/v1`)

| Resource | Routes |
|---|---|
| Health | `GET /health` |
| Sessions | `POST /sessions` (login; requires `totp_code` if 2FA is active), `GET /sessions/current`, `DELETE /sessions/current` |
| Users | `GET /users` (admin), `POST /users` (registration; admin may set `is_admin`), `GET /users/{id}`, `PUT /users/{id}`, `PATCH /users/{id}`, `DELETE /users/{id}` (admin or the user themself), `GET /users/me`, `PATCH /users/me` |
| Password | `PUT /users/me/password` |
| 2FA | `POST /users/me/two-factor` (pending secret + otpauth URI), `POST /users/me/two-factor/verifications` (activates with a code), `DELETE /users/me/two-factor` (deactivates, requires a code) |
| Nodes (admin) | `GET /nodes`, `POST /nodes`, `GET /nodes/{id}`, `PUT /nodes/{id}`, `PATCH /nodes/{id}`, `DELETE /nodes/{id}` (`409` if it has servers), `GET /nodes/{id}/stats/stream` (WS) |
| Allocations (admin) | `GET /nodes/{id}/allocations`, `POST /nodes/{id}/allocations`, `GET /allocations/{id}`, `PATCH /allocations/{id}`, `DELETE /allocations/{id}` |
| Servers | `GET /servers` (users see their own; admin sees all, filter `?owner_id=`), `POST /servers` (`202`, `provisioning`), `GET /servers/{id}`, `PUT /servers/{id}`, `PATCH /servers/{id}`, `DELETE /servers/{id}` (`202`, `deleting`) |
| Power | `POST /servers/{id}/power-actions` (`{ "action": "start" \| "stop" \| "restart" \| "kill" }` → `202`), `GET /servers/{id}/power-actions` (history) |
| Real time | `GET /servers/{id}/stats/stream` (WS), `GET /servers/{id}/console` (bidirectional WS) |
| Audit logs (admin) | `GET /logs` (`log list`), `GET /logs/{id}` (`log view`), `GET /logs/integrity` (`log list`); `DELETE /logs` is absent (`405`) |
| Audit logs (scoped) | `GET /organizations/{id}/audit-logs` (membership-scoped), `GET /me/audit-logs` (caller's own entries) |


Audit list endpoints use cursor pagination instead of `page`/`per_page`: they accept `cursor` (the last seen sequence) and `limit` (bounded), return `{ "data": [...], "meta": { "next_cursor": ... } }` newest first, apply filters in SQL, and send `Cache-Control: no-store`.
A new resource = an `http-<resource>` crate, one handler per method, its own DTOs, routes registered with `utoipa-axum`. Requests that create, delete or trigger power actions only enqueue jobs; the worker talks to the agent.
