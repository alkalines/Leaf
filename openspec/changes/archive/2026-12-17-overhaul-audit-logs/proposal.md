# Proposal

## Why

The panel has an early audit log: six coarse kinds, entries appended best-effort after an action, no organization or system-decision coverage, no actor context beyond a user id, and an administrator can delete or prune entries through the API and the Operations screen. That is not enough to answer who changed an organization, what an administrator did to it, what the system decided on its own, or why a server changed state — and it lets an actor erase their own trail. The panel needs one authoritative, immutable, crash-safe audit ledger with server-side scoping and dedicated interface views.

## What Changes

- **Unified audit ledger:** replace the six-kind best-effort log with an append-only ledger covering administrator actions, organization activity, user account actions, system decisions, status transitions, authentication and API-token events, and node/daemon reports. Entries carry actor context (kind, id, display label, role, authentication method, API token), organization, subjects, outcome, source, client address and user agent, correlation and intent ids, redacted parameters, and previous/new values.
- **Immutable and tamper-evident:** entries are never updated or deleted by the application. The database rejects updates and deletes, and each entry is hash-chained to the previous one so an integrity check detects tampering. **BREAKING:** `DELETE /api/v1/logs`, log pruning, log rotation, and the `log delete` permission are removed; the interface offers no delete or prune control.
- **Crash-safe capture:** database mutations and their audit entries commit in one transaction, failing closed when the audit write cannot commit. Operations with external side effects append a durable intent before the side effect and an outcome after, with idempotent event ids; startup and periodic reconciliation append an interrupted outcome for orphaned intents without rewriting the intent.
- **Organization and administrator audit:** organization creation, settings, membership, invitations, role changes, ownership transfers, organization API keys, and every member, administrator, token, or system action affecting the organization are recorded and readable from the organization's audit view. Administrator actions on organizations, users, roles, nodes, servers, settings, and their own accounts appear in the global administrator audit feed. Organization owners and admins see the full organization log; regular members see only their own entries; non-members receive 404.
- **Server-side scoping:** the global administrator feed requires `log list` and respects node-restricted roles; organization endpoints resolve membership from the verified session or token on every request, never trust a client-supplied organization or actor id, return 404 for cross-organization access, and constrain organization-owned API tokens to their organization. Filters and cursor pagination are applied server-side with `Cache-Control: no-store`.
- **Interface:** a dedicated permission-gated administrator Audit Logs screen with filters and an entry detail view; an organization Audit Log view; an account activity view for the caller's own entries. The Operations screen loses its audit log section and prune form. Screens follow the shared interface primitives and data grid.
- **Pelican compatibility:** the Pelican-parity activity log is adapted to the same audit sink and shared event vocabulary. Operational activity feeds and daemon ingestion keep their per-server feed and retention behavior, while administrative, organization, system, security, and status audit entries live in the immutable ledger and never appear in user or server feeds.

## Capabilities

### New Capabilities

- None.

### Modified Capabilities

- `audit-logs`: replace the six-kind deletable log with the unified immutable ledger, organization and administrator coverage, system decisions, status changes, crash-safe capture, server-side scoping, query endpoints, and interface views.
- `organizations`: the organization management navigation gains an Audit Log link, and organization audit visibility follows organization membership roles.

## Impact

`backend/crates/domain/domain-audit` (new), `backend/crates/app/app-audit` (new), `backend/crates/http/http-audit` (new), existing `app-*` services and `http-*` routes for capture points, `domain-operations` and `http-operations` for the retired log model and routes, `domain-access` for retiring `log delete`, `infra/persistence` and `infra/db-migration` for the ledger schema, chain locking, transaction-aware append, and update/delete rejection, `backend/bins/api` and `backend/bins/worker` for wiring and reconciliation, the OpenAPI document and regenerated frontend client, the admin, organization, and account interface views, the Pelican-parity activity-log plan and tasks, and `docs/agents/rest-api.md`, `docs/agents/architecture.md`, `docs/agents/base.md`, and `docs/agents/interface.md` when the change is archived.
