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
- Lists: `?page=1&per_page=25` (`per_page` defaults to 25 and caps at 200), free-text `?search=` (trimmed, case-insensitive against the resource's label fields), filter by field (`?status=running`), sorting `?sort=-created_at,name`. Response `{ "data": [...], "meta": { "page", "per_page", "total" } }`. Structured advanced search uses one URL-encoded JSON `filter` query parameter carrying `{ "combinator": "and" | "or", "rules": [{ "field", "op", "value" }] }` (at most 10 rules, each value at most 200 characters); each endpoint's query struct accepts the shared `page`, `per_page`, `search`, and `filter` parameters alongside its own filters, validates the field/operator allowlist, parses values to its domain types, rejects malformed filters or unknown fields or operators with `422`, and applies filters only inside the caller's existing permission and visibility scope. Single item: the object directly.
- `snake_case` JSON, RFC 3339 UTC dates.
- Errors in RFC 9457 (`application/problem+json`): `{ type, title, status, detail, errors: { field: [msgs] } }`. Codes: `400` malformed, `401` not logged in, `403` no permission, `404` nonexistent or invisible to the user, `409` conflict or invalid transition, `422` validation, `429` rate limit.
- A long operation returns `202` with the resource in an intermediate status; the client follows up via `GET` or WebSocket.
- WebSockets are read sub-resources: `/servers/{id}/stats/stream`, `/servers/{id}/console`.
- Every endpoint documented in OpenAPI (`utoipa`), with all response codes.

## Route map (`/api/v1`)

| Resource | Routes |
|---|---|
| Health | `GET /health` (public); `GET /panel/health`, `POST /panel/health/refresh` (`health view`) |
| Sessions | `POST /sessions` (login; requires `totp_code` if 2FA is active), `GET /sessions/current`, `DELETE /sessions/current` |
| Users | `GET /users` (admin), `POST /users` (registration; admin may set `is_admin`), `GET /users/{id}`, `PUT /users/{id}`, `PATCH /users/{id}`, `DELETE /users/{id}` (admin or the user themself), `GET /users/me`, `PATCH /users/me` |
| Password | `PUT /users/me/password` |
| 2FA | `POST /users/me/two-factor` (pending secret + otpauth URI), `POST /users/me/two-factor/verifications` (activates with a code), `DELETE /users/me/two-factor` (deactivates, requires a code) |
| Roles and permissions | `GET /permissions`, `GET /server-permissions`, `GET /roles`, `POST /roles`, `GET /roles/{id}`, `PATCH /roles/{id}`, `DELETE /roles/{id}`, `POST /users/{id}/roles`, `DELETE /users/{id}/roles/{role_id}` |
| Nodes (admin) | `GET /nodes`, `POST /nodes`, `GET /nodes/{id}`, `PUT /nodes/{id}`, `PATCH /nodes/{id}`, `DELETE /nodes/{id}` (`409` if it has servers), `GET /nodes/{id}/stats/stream` (WS), `GET /nodes/{id}/overview`, `GET /nodes/{id}/probe`, `GET /nodes/{id}/configuration`, `GET /nodes/{id}/diagnostics`, `POST /nodes/{id}/bulk-power`, `GET /nodes/{id}/os-images` (Linux Containers Incus image catalog for the node; requires `media list`, honors node visibility, supports `search` and `filter` pagination), `GET /nodes/{id}/locations`, `POST /nodes/{id}/locations` (`201`; directory paths outside every allowed storage parent are `422`; the change is pushed to the node and a push failure is reported on the response), `PATCH /nodes/{id}/locations/{name}`, `DELETE /nodes/{id}/locations/{name}` (`204`) |
| Media | `GET /templates`, `POST /templates` (carries `variant`, `alias`, `source_kind`, and `download_mode` of `dynamic` or `all_nodes`; `version` is the release; template views return `download_mode`; Incus sources default to `dynamic`, URL and file sources default to `all_nodes`, dynamic URL or file templates and unknown modes are `422`), `PATCH /templates/{id}`, `DELETE /templates/{id}`, `GET /isos`, `POST /isos`, `DELETE /isos/{id}`, `GET /media-groups`, `POST /media-groups`, `PUT /media-groups/{id}`, `DELETE /media-groups/{id}`, `POST /nodes/{id}/media/refresh` (media groups control visibility only with no artwork field; there are no `/distributions` routes) |
| Allocations (admin) | `GET /nodes/{id}/allocations`, `POST /nodes/{id}/allocations`, `POST /nodes/{id}/allocations/bulk`, `GET /allocations/{id}`, `PATCH /allocations/{id}`, `DELETE /allocations/{id}` |
| Allocations (creation) | `GET /allocations/available?node_id=` (any session that can see the node; free allocations only) |
| Storage (admin) | `GET /storage/pools`, `POST /storage/pools`, `DELETE /storage/pools/{id}` (`409` when in use), `POST /storage/nodes/{id}/capacity`, `GET /storage/nodes/{id}/pools` (pools the node reports), `POST /storage/nodes/{id}/pools` (`201`; creates the Incus pool on the node through the control endpoint, `409` when it exists, `422` for an unknown driver or malformed source, `503` and no panel record when the node is unreachable), `PATCH /storage/nodes/{id}/pools/{name}` (updates the pool's source and configuration on the node), `DELETE /storage/nodes/{id}/pools/{name}` (`204`; `409` when a volume or server disk uses the pool), `GET /storage/servers`, `POST /storage/servers`, `GET /storage/orphans`, `DELETE /storage/orphans/{id}`, `POST /storage/nodes/{id}/orphans`, `GET /storage/nodes/{id}/health`, `POST /storage/nodes/{id}/health` |
| Servers | `GET /servers` (users see their own; admin sees all, filter `?owner_id=`), `POST /servers` (`202`, `provisioning`; a dynamic Incus template is usable on any node and uses `images:<alias>`, while an `all_nodes` template requires node availability), `GET /servers/{id}`, `PUT /servers/{id}`, `PATCH /servers/{id}`, `DELETE /servers/{id}` (`202`, `deleting`; `?force=true` force-deletes and reports any node error, `?keep_backups=true` keeps backups) |
| Server access | `GET /servers/{id}/access`, `GET /servers/{id}/subusers`, `POST /servers/{id}/subusers`, `GET /servers/{id}/subusers/{user_id}`, `PATCH /servers/{id}/subusers/{user_id}`, `DELETE /servers/{id}/subusers/{user_id}`, `GET /servers/{id}/sftp/credentials`, `POST /servers/{id}/sftp/credentials` |
| Server configuration | `GET /servers/{id}/allocations`, `POST /servers/{id}/allocations`, `PATCH /servers/{id}/allocations/{allocation}`, `DELETE /servers/{id}/allocations/{allocation}`, `GET /servers/{id}/addresses`, `GET /servers/{id}/startup`, `PATCH /servers/{id}/startup`, `POST /servers/{id}/startup/docker-image`, `PUT /servers/{id}/startup/variable`, `GET /servers/{id}/volumes`, `GET /servers/{id}/disks` |
| Power | `POST /servers/{id}/power-actions` (`{ "action": "start" \| "stop" \| "restart" \| "kill" }` → `202`), `GET /servers/{id}/power-actions` (history) |
| Real time | `GET /servers/{id}/stats/stream` (WS), `GET /servers/{id}/console` (bidirectional WS) |
| Activity (compatibility) | `GET /activity` (caller's account feed), `GET /admin/activity` (`log list`), `GET /servers/{id}/activity` (server operational feed); all three are projections of the audit ledger |
| Files | `GET /servers/{id}/files`, `POST /servers/{id}/files`, `DELETE /servers/{id}/files`, `GET /servers/{id}/files/search`, `GET /servers/{id}/files/download`, `POST /servers/{id}/files/directory`, `POST /servers/{id}/files/copy`, `POST /servers/{id}/files/rename`, `POST /servers/{id}/files/compress`, `POST /servers/{id}/files/decompress`, `POST /servers/{id}/files/pull`, `POST /servers/{id}/files/signed-url`, `PUT /servers/{id}/files/permissions` |
| Schedules | `GET /servers/{id}/schedules`, `POST /servers/{id}/schedules`, `POST /servers/{id}/schedules/import`, `GET /servers/{id}/schedules/{schedule}`, `PATCH /servers/{id}/schedules/{schedule}`, `DELETE /servers/{id}/schedules/{schedule}`, `POST /servers/{id}/schedules/{schedule}/execute`, `GET /servers/{id}/schedules/{schedule}/export`, `POST /servers/{id}/schedules/{schedule}/tasks`, `PATCH /servers/{id}/schedules/{schedule}/tasks/{task}`, `DELETE /servers/{id}/schedules/{schedule}/tasks/{task}` |
| Databases | `GET /database-hosts`, `POST /database-hosts`, `GET /database-hosts/{id}`, `PATCH /database-hosts/{id}`, `DELETE /database-hosts/{id}`, `GET /servers/{id}/databases`, `POST /servers/{id}/databases`, `DELETE /servers/{id}/databases/{database_id}`, `POST /servers/{id}/databases/{database_id}/rotate-password`, `POST /servers/{id}/databases/{database_id}/backup` |
| Mounts | `GET /mounts`, `POST /mounts`, `GET /mounts/{id}`, `PATCH /mounts/{id}`, `DELETE /mounts/{id}`, `GET /mounts/{id}/nodes`, `POST /mounts/{id}/nodes`, `DELETE /mounts/{id}/nodes/{node_id}`, `GET /mounts/{id}/eggs`, `POST /mounts/{id}/eggs`, `DELETE /mounts/{id}/eggs/{egg_id}`, `GET /mounts/{id}/servers`, `POST /mounts/{id}/servers`, `DELETE /mounts/{id}/servers/{server_id}`, `GET /servers/{id}/mounts`, `POST /servers/{id}/mounts`, `DELETE /servers/{id}/mounts/{mount_id}` |
| Eggs | `GET /eggs`, `POST /eggs`, `GET /eggs/{id}`, `PATCH /eggs/{id}`, `DELETE /eggs/{id}`, `POST /eggs/import`, `GET /eggs/{id}/export`, `POST /eggs/{id}/update-check`, `GET /eggs/{id}/variables`, `POST /eggs/{id}/variables`, `GET /eggs/{id}/variables/{variable_id}`, `PATCH /eggs/{id}/variables/{variable_id}`, `DELETE /eggs/{id}/variables/{variable_id}`, `GET /egg-catalog`, `POST /egg-catalog/refresh`, `POST /egg-catalog/imports` |
| Webhooks | `GET /webhooks`, `POST /webhooks`, `GET /webhooks/{id}`, `PATCH /webhooks/{id}`, `DELETE /webhooks/{id}`, `GET /webhooks/types`, `GET /webhooks/events`, `GET /webhooks/{id}/deliveries`, `POST /webhooks/{id}/test`, `POST /webhooks/{id}/restore`, `POST /webhooks/{id}/replicate` |
| Backups | `GET /backups/servers`, `POST /backups/servers`, `DELETE /backups/servers/{id}`, `POST /backups/servers/{id}/test`, `GET /backups/plans`, `POST /backups/plans`, `DELETE /backups/plans/{id}`, `GET /backups/history`, `GET /backups/panel`, `POST /backups/panel`, `GET /backups/settings`, `PUT /backups/settings`, `GET /backups/orphaned`, `POST /backups`, `GET /backups/{id}`, `PATCH /backups/{id}`, `DELETE /backups/{id}`, `POST /backups/{id}/restore`, `POST /backups/{id}/download`, `POST /backups/{id}/complete`, `POST /backups/{id}/fail`, `POST /backups/{id}/create-server`, `GET /servers/{id}/backups`, `POST /servers/{id}/backups`, `POST /servers/{id}/backups/restore-s3`, `POST /servers/{id}/backups/restore-url` |
| Transfers | `GET /servers/{id}/transfer`, `POST /servers/{id}/transfer`, `DELETE /servers/{id}/transfer`, `POST /servers/{id}/transfer/report`, `POST /servers/{id}/transfers`, `GET /nodes/{id}/transfer-batches`, `POST /nodes/{id}/transfer-batches`, `DELETE /transfer-batches/{id}` |
| Extensions and points | `GET /extensions`, `GET /extensions/{id}`, `DELETE /extensions/{id}`, `POST /extensions/import`, `POST /extensions/install`, `POST /extensions/{id}/enable`, `POST /extensions/{id}/disable`, `POST /extensions/{id}/update`, `POST /extensions/{id}/update-from-source`, `GET /extensions/{id}/settings`, `PUT /extensions/{id}/settings`, `PUT /extensions/order`, `GET /extensions/points`, `GET /extensions/hub`, `GET /extensions/hub/search`, `POST /extensions/hub/{id}/install`, `POST /extensions/hub/{id}/update` |
| Installer | `GET /installer`, `GET /installer/requirements`, `GET /installer/eggs`, `POST /installer/steps/requirements`, `POST /installer/steps/environment`, `POST /installer/steps/database`, `POST /installer/steps/content`, `POST /installer/steps/cache`, `POST /installer/steps/queue`, `POST /installer/steps/session`, `POST /installer/complete` (unauthenticated first-run wizard) |
| Panel logs (admin) | `GET /panel/logs`, `POST /panel/logs/delete`, `GET /panel/logs/{name}`, `DELETE /panel/logs/{name}`, `GET /panel/logs/{name}/download`, `GET /panel/logs/{name}/tail`, `POST /panel/logs/{name}/upload` |
| Notifications | `GET /servers/{id}/notification-preferences`, `PUT /servers/{id}/notification-preferences`, `GET /notices`, `POST /notices`, `PATCH /notices/{id}`, `DELETE /notices/{id}`, `POST /notices/{id}/dismiss` |
| Audit logs (admin) | `GET /logs` (`log list`), `GET /logs/{id}` (`log view`), `GET /logs/integrity` (`log list`); `DELETE /logs` is absent (`405`) |
| Audit logs (scoped) | `GET /organizations/{id}/audit-logs` (membership-scoped), `GET /me/audit-logs` (caller's own entries), `GET /servers/{id}/audit-logs` (server-scoped audit ledger) |

Page-based list endpoints accept the shared page, search, and structured-filter contract: `page`, `per_page` (max 200), `search`, and one URL-encoded JSON `filter` (`{ "combinator", "rules": [{ "field", "op", "value" }] }`). Each endpoint validates its own field/operator allowlist and rejects malformed or unknown filters with `422`; filters only narrow rows inside the caller's existing permission and visibility scope, and values are data rather than SQL or ORM fragments. The legacy `GET /servers/{id}/activity` route is a compatibility projection of audit entries, while `GET /servers/{id}/audit-logs` is the server-scoped audit feed. `GET /servers/{id}/sftp/credentials` returns the caller's credential or null and `POST` generates a new one.

Audit list endpoints support both cursor pagination (`cursor`, `limit`, `meta.next_cursor`) and page-numbered pagination (`page`, `per_page`, `meta.total`): they return `{ "data": [...], "meta": { "next_cursor": ..., "total": ... } }` newest first, apply filters and search in SQL, and send `Cache-Control: no-store`. Audit entries are never pruned by application settings.
A new resource = an `http-<resource>` crate, one handler per method, its own DTOs, routes registered with `utoipa-axum`. Requests that create, delete or trigger power actions only enqueue jobs; the worker talks to the agent.

## Node transport

Node-facing routes do not accept a bearer token as authentication. Both directions
use a hybrid post-quantum E2EE session:

- `POST /api/v1/node-agent/handshake` establishes a session. The node sends a
  signed `Hello` naming the node id, suite, session id, ephemeral keys, nonce,
  and timestamp; the panel answers a signed `Reply` only when the node has an
  active registered identity. The panel verifies the node identity and rejects
  unknown or revoked nodes with `403`.
- Every node request body is an `Envelope` carrying the version, suite,
  session id, direction, sequence, request id, timestamp, ciphertext, and
  authentication tag. The panel authenticates the envelope against the active
  node identity, decrypts the body, runs the route, and seals the response with
  the same request id. Token-only, tampered, replayed, foreign-node, and
  expired-session requests are refused.
- The protected routes are `/api/v1/node-agent/nodes/{id}/configuration`,
  `/api/v1/node-agent/nodes/{id}/reset`, `/api/v1/nodes/{id}/activity`,
  `/api/remote/*`, backup completion/failure reports, and transfer reports.
  The envelope fields and suite match `pq-envelope`'s codec and codec tests.
- `POST /api/v1/nodes/{id}/enroll` carries a bootstrap message sealed to the
  panel's long-term KEM key. It contains the one-time enrollment token, CSR, and
  the node's public signing and KEM keys; the response carries the certificate,
  CA, and a panel-signed node binding sealed to the node's KEM key.
- Rotating a node credential revokes its active identity and closes its active
  sessions; deletion revokes and removes the identity. Re-enrollment is possible
  only with the current token. Rotating the panel identity changes every pinned
  fingerprint and requires re-enrolling every node.
- Private identity keys never appear in API responses, OpenAPI documents, logs,
  database rows, or generated node configuration. Only public keys and the
  SHA-256 fingerprint are exposed in `config.yml`, node configuration, and
  administrator node views.
