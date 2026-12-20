# Proposal

## Why

Leaf currently records operational history in a separate `activity_logs` store, keeps task state in a mutable `tasks` table with no event history, and exposes an admin Activity Logs screen that stacks Activity, Tasks, Alerts, Audit Logs, and Panel logs. This splits the same event across different schemas, visibility rules, retention policies, and UIs, and leaves many actions out of the audit ledger.

## What Changes

- Store every operational activity event in the immutable audit ledger (`audit_entries`) through the shared audit sink; remove the separate `activity_logs` and `activity_subjects` tables.
- Keep the existing activity read endpoints and DTOs as compatibility projections over the audit ledger so clients and tests do not break while the interface moves to Audit Logs.
- Record async task lifecycle transitions (`queued`, `started`, `succeeded`, `failed`, `cancelled`) in the audit ledger through an audited task repository decorator.
- Restrict the admin Tasks surface to the live queue (`queued` and `running`); finished tasks are read from Audit Logs.
- Replace the admin Activity Logs screen with an Audit Logs screen that shows Audit Logs, the live Tasks queue, Alerts, and Panel logs; redirect legacy log routes to `/admin/audit-logs`.
- Make the server Activity Log page use the server audit feed instead of the legacy activity feed.
- Redefine `activity_hide_admin` as a server-feed redaction setting: administrator actions always appear, but when enabled non-administrator server viewers do not see administrator client addresses, user agents, or other sensitive client details.
- Stop pruning audit history; the audit ledger is retained indefinitely and the activity retention control is removed from the interface.
- Update specs, docs, tests, and the frontend API calls to match the unified ledger.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `audit-logs`: the audit ledger becomes the only append-only event store, gains task lifecycle events, and defines server-feed visibility and administrator client-detail redaction.
- `activity-log`: operational activity records are stored in the audit ledger and the existing activity feeds are read-only projections of audit entries.
- `tasks`: the Tasks surface shows only active tasks (`queued` and `running`) and completed task history is read from Audit Logs.
- `admin-console`: the administration screen becomes Audit Logs with the live Tasks queue, Alerts, and Panel logs, and legacy log routes redirect.
- `interface`: the server Activity Log page is backed by the server audit feed and the admin navigation exposes Audit Logs instead of Activity Logs.
- `panel-settings`: `activity_hide_admin` hides administrator client details from server feeds rather than hiding administrator actions; activity retention is removed.

## Impact

Backend crates `domain-audit`, `app-audit`, `app-operations`, `infra/persistence`, `infra/db-migration`, `http-audit`, `http-operations`, `http-remote`, `http-servers`, `http-core`, `bins/api`, and `bins/worker`. Frontend components and routes under `frontend/src/components/admin`, `frontend/src/features/audit`, `frontend/src/features/servers`, `frontend/src/routes/_app`, and their tests. Existing activity HTTP endpoints remain available as compatibility projections; no OpenAPI client regeneration is required for this change.
