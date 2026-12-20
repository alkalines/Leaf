# Tasks

## 1. Domain audit model

- [x] 1.1 Add the `Task` audit category and `task.queued`, `task.started`, `task.succeeded`, `task.failed`, and `task.cancelled` events to `domain-audit`, and extend the round-trip tests to cover the new category and events
- [x] 1.2 Extend `ActivityDraft` with optional outcome and node id, add the conversion helper to `AuditDraft` that stores the description in redacted properties, and add unit tests for conversion, actor fallback, and description redaction
- [x] 1.3 Add contract tests for the audit sink activity conversion and the non-pruning compatibility projection, then update the in-memory fakes to match

## 2. Persistence and migration

- [x] 2.1 Implement `PgAuditSink::append_activity` as an audit-ledger append, remove the dual activity mirror from `append_with_activity`, and verify the persistence audit tests cover the unified write
- [x] 2.2 Implement `query_activity` as an audit-entry projection and make `prune_activity` a no-op, updating the persistence and port contract tests for the new behavior
- [x] 2.3 Add a migration dropping `activity_logs`, `activity_subjects`, the no-update trigger, and its function, and verify the migration list and persistence test setup no longer reference the dropped tables

## 3. Task lifecycle auditing

- [x] 3.1 Add `AuditedTaskRepository` in `app-operations` emitting queued, started, succeeded, failed, and cancelled audit entries, with service tests covering each transition and progress-only updates
- [x] 3.2 Wire `AuditedTaskRepository` around `PgTaskRepository` in the API and worker composition roots and verify the worker and API tests still construct operations services
- [x] 3.3 Add an `active` filter to task queries and repository filtering for queued and running tasks, with HTTP router tests for `GET /api/v1/tasks?active=true`

## 4. Server feed visibility

- [x] 4.1 Extend the audit server scope to support administrator client-detail redaction while keeping every entry visible, with domain and service tests for owner, subuser, administrator, and setting-off cases
- [x] 4.2 Update `GET /api/v1/servers/{id}/audit-logs` to apply `activity_hide_admin` client redaction for non-administrator viewers and verify the router tests cover hidden admin client details and visible admin actions
- [x] 4.3 Update the legacy server activity feed to keep administrator actions and redact restricted client details instead of dropping entries, and update the activity feed tests

## 5. Frontend Audit Logs interface

- [x] 5.1 Make `/admin/audit-logs` the Audit Logs screen with Audit Logs, live Tasks, Alerts, and Panel logs sections, redirect the legacy log routes, and remove the separate Activity section
- [x] 5.2 Update the admin navigation, permissions, and shell tests for the Audit Logs entry and redirects
- [x] 5.3 Switch the server Activity Log page to the server audit feed and update the server navigation, access, and parity tests
- [x] 5.4 Filter the live Tasks table to `active=true`, update the settings copy for `activity_hide_admin`, remove the activity retention control, and verify the focused frontend tests

## 6. Specs and documentation

- [x] 6.1 Update the active `minimal-interface` delta specs and `docs/agents/rest-api.md`, `docs/agents/interface.md`, and `docs/agents/frontend.md` to describe Audit Logs as the unified history and the live Tasks queue
- [x] 6.2 Run `openspec validate --all --strict` and confirm the change and updated deltas validate cleanly

## 7. Verification

- [x] 7.1 Run the frontend lint, format check, tests, and build and report results
- [x] 7.2 Run the backend format, clippy, and tests or report the Docker socket blocker with the exact commands

## Workflow follow-up

- Archive `unify-audit-logs` after implementation and verification are complete.
- Sync the delta specs into the main specs during archive.
