# Design

## Context

See `proposal.md` for motivation. The audit ledger already provides immutable hash-chained entries, redaction, cursor pagination, scopes, and a shared sink. Activity records use the same closed event catalog but a second table, a weaker schema, a 50-row in-memory query path, and a separate retention job. Tasks are mutable queue rows with no audit trail, and `server:task.*` events refer to cron schedule tasks rather than the async task queue.

The existing activity HTTP endpoints and DTOs are part of the generated OpenAPI client, and the backend toolchain cannot be rebuilt in this environment because the Docker socket is unavailable. The design therefore keeps the legacy activity endpoints and DTOs as compatibility projections over the audit ledger instead of deleting them and forcing an OpenAPI regeneration.

## Goals / Non-Goals

**Goals:**
- Make `audit_entries` the only append-only event store in the panel.
- Preserve existing activity endpoint contracts while removing the activity tables and dual writes.
- Record every asynchronous task lifecycle transition in the audit ledger and keep the Tasks screen to the active queue.
- Make the admin and server interfaces read Audit Logs directly.
- Keep the hash chain intact and retain audit entries indefinitely.

**Non-Goals:**
- Rebuilding the audit hash algorithm or changing existing chain entries.
- Changing the generated OpenAPI client or adding new HTTP DTO fields.
- Implementing streaming task output logs; task failure/success details stay in audit properties and existing install/console surfaces.
- Reworking webhook delivery records, alerts, monitoring samples, or panel log files.

## Decisions

### 1. Activity writes become audit writes at the sink

`AuditSink::append_activity` converts an `ActivityDraft` into an `AuditDraft` and appends it through the normal hash-chained path. `ActivityDraft` gains optional outcome, node id, and description handling; the description is stored inside redacted `properties` so the existing audit hash schema does not change. `append_with_activity` callers are migrated to `append` and the mirror is removed so an action produces one audit entry, not two.

The existing `query_activity` and `prune_activity` repository methods are kept temporarily as projections over `audit_entries`: query filters audit entries by event/actor/server/organization/time and maps them to `ActivityEntry`; prune is a no-op returning zero. This keeps the legacy activity endpoints and their tests working without changing the OpenAPI contract.

Alternative rejected: deleting all activity types and endpoints in the same change. It would force regenerating the OpenAPI client and rewriting a large test surface while backend verification is blocked.

### 2. Drop the activity tables in a new migration

A new migration after `m20261220_000002_activity_logs` drops `activity_subjects`, `activity_logs`, the no-update trigger, and its function. The old migration stays as history. Because the repository is pre-merge and no production data is targeted, no backfill is performed; the compatibility query path reads audit entries only.

### 3. Audited task repository decorator

An `AuditedTaskRepository` decorator wraps any `TaskRepository` with the shared `AuditSink` and clock. It emits `task.queued` on create and compares status before and after update to emit `task.started`, `task.succeeded`, `task.failed`, or `task.cancelled`. Task subjects become audit subjects (`task`, plus `server` or `node` when applicable), and the task actor or system actor is recorded. Progress-only updates emit no audit entry.

The decorator is wired in the API and worker composition roots around `PgTaskRepository`, so every service that creates or updates tasks is covered without threading an audit sink through every caller. Alternative rejected: adding audit calls to each task creation site; there are many and future task types would silently miss the trail.

### 4. Live Tasks queue filter

`GET /api/v1/tasks` accepts an `active=true` query parameter that restricts results to `queued` and `running`. The frontend Operations section requests that filter. Completed, failed, and cancelled tasks remain in the `tasks` table as queue state but disappear from the live view and are inspected through Audit Logs.

### 5. Server feed administrator client redaction

`AuditScope::Server` gains a client-detail policy: administrators see everything; non-administrators see client details for owner and subuser actors, and when `activity_hide_admin` is enabled they see administrator entries with IP and user agent removed. Administrator actions are never filtered out. The legacy activity server feed mirrors this by keeping all entries and redacting restricted client details instead of dropping rows.

### 6. Frontend navigation and views

`/admin/audit-logs` becomes the primary administration screen and stacks Audit Logs, the live Tasks queue, Alerts, and Panel logs. The old `/admin/activity-logs`, `/admin/activity`, `/admin/operations`, and `/admin/logs` routes redirect there. The separate Activity section is removed. The server Activity Log page switches to the existing server audit feed. The activity retention control is removed from Limits & Security while the backend settings DTO keeps the field for API compatibility.

## Risks / Trade-offs

- [Hash-chain write contention] → Operational events already use the shared sink; task transitions add only lifecycle entries, not progress updates. Batch appends remain a future optimization.
- [Legacy activity projection event names] → Dual-write callers now emit only the audit event; tests that asserted the old mirror event are updated to assert the audit event.
- [Task audit failures] → The decorator propagates audit sink errors after the task write; callers fail rather than silently losing the audit trail. A transactional task-plus-audit unit of work remains future work.
- [No backend compiler in this environment] → Changes are kept small and checked against existing types and tests; backend checks are reported as blocked by the Docker socket.

## Migration Plan

1. Add task category/events and activity conversion in `domain-audit`.
2. Update the audit sink and repository projections in persistence; add the drop migration.
3. Wire the audited task repository in the API and worker bins.
4. Update HTTP task filtering and server feed redaction.
5. Update frontend screens, routes, settings copy, and tests.
6. Validate OpenSpec and frontend checks; report backend checks as blocked when Docker is unavailable.
