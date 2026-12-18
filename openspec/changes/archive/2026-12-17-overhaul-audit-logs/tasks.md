# Tasks

## 1. Audit domain model and ports

- [x] 1.1 Add `domain-audit` with `AuditEntry`, `AuditEvent`, `AuditCategory`, `AuditOutcome`, `Actor`, `AuditSubject`, `FieldChange`, `AuditQuery`, `AuditScope`, and `AuditDraft`, plus the canonical hash function and redaction rules; verify unit tests cover event and category round-trip, secret redaction for passwords, tokens, hashes, headers, and credentials, size bounds, unchanged-save suppression, and hash stability independent of JSON key order
- [x] 1.2 Add the `AuditSink`, `AuditRepository`, and `AuditUnitOfWork` ports with in-memory fakes and contract suites covering append, idempotent event id, query filters, cursor ordering, integrity verification, and transaction-scoped append; verify the contract suite runs against the fake
- [x] 1.3 Retire the old `AuditLogEntry`, `AuditLogKind`, `AuditLogFilter`, `AuditLogRepository`, `log delete` permission, and their usages from `domain-operations` and `domain-access`; verify catalog and domain tests pass with the retired model gone

## 2. Ledger persistence and crash safety

- [x] 2.1 Add the additive migration creating `audit_entries`, `audit_subjects`, and `audit_chain_head` with indexes, the update/delete rejection trigger, and insert/select-only grants, backfilling existing `audit_logs` rows as legacy entries and dropping the old table; verify database tests reject update and delete, preserve legacy entries, and apply the migration on the dev Postgres
- [x] 2.2 Implement `PgAuditRepository` with head-locked hash-chain append, idempotent event id, SQL-filtered queries with cursor pagination, and chain verification; verify repository contract tests and database tests cover concurrent appends, duplicate event id, tamper detection with the first broken sequence, and stable paging while appending
- [x] 2.3 Implement the SeaORM transaction-scoped `AuditUnitOfWork` and the shared `AuditSink` facade that can append an audit entry and an optional Pelican activity row in one transaction; verify database tests cover commit together, rollback on audit failure, and activity mirror in the same transaction

## 3. Application service, capture points, and reconciliation

- [x] 3.1 Add `app-audit` with `AuditService` for recording, querying, scope resolution, integrity checks, and reconciliation; verify service tests with fakes cover global, organization, self, token, and node-restricted scopes, cross-organization 404, regular member own-only, IP and user-agent visibility, and no-store query metadata
- [x] 3.2 Migrate organization, access, user, auth, session, API-key, and IP services to record audit entries through the sink: organization creation and settings, membership add/remove/role change, invitation send/accept/reject/expire, ownership transfer, organization API key changes, role CRUD and assignment, administrator self-actions, login and logout, failed login, password change, session revocation, API calls, allowlist refusals, and IP allocation changes; verify representative service tests assert actor, organization, subject, previous/new values, and outcome
- [x] 3.3 Migrate server, node, operations, platform, networking, backup, and transfer services to record lifecycle actions, status transitions, and system decisions through the sink: server create/edit/power/rebuild/clone/migrate/resize/backup/restore/suspend/delete, node maintenance and status changes, CPU auto-suspend with threshold and sample, failed provisioning/install/reinstall/restore, panel settings, support access, and updates; verify service tests cover manual and automatic status transitions, system actor decisions, and unchanged saves producing no entry
- [x] 3.4 Implement durable intent and outcome capture for external side effects and the startup/periodic reconciler in the worker; verify service tests cover intent before the call, outcome after success or failure, crash between intent and outcome reconciled to interrupted without rewriting the intent, and idempotent retry with the same event id

## 4. Audit HTTP API and wiring

- [x] 4.1 Add `http-audit` with `GET /api/v1/logs`, `GET /api/v1/logs/{id}`, `GET /api/v1/logs/integrity`, `GET /api/v1/organizations/{id}/audit-logs`, and `GET /api/v1/me/audit-logs`, and remove `DELETE /api/v1/logs` and the prune handler; verify router tests cover permissions, filters, cursor pagination, `Cache-Control: no-store`, 405 on delete, 403 without `log view`, 404 for cross-organization access, node-restricted scoping, organization-token confinement, and hidden client addresses
- [x] 4.2 Wire `domain-audit`, `app-audit`, and `http-audit` into `AppState`, `bins/api`, and `bins/worker`, register the routes and OpenAPI paths, and regenerate the frontend client; verify `cargo nextest run --workspace` and `just gen-api` succeed

## 5. Audit interface

- [x] 5.1 Add the permission-gated administrator Audit Logs screen under the Operations category with server-side filters, the shared data grid, an entry detail view, and no delete or prune controls; remove the audit table and prune form from the Operations screen; verify component tests cover filtering, detail changes, hidden navigation without `log list`, and absence of delete controls
- [x] 5.2 Add the organization Audit Log view and the account activity view, with the organization navigation link and owner/admin versus member visibility enforced by the API; verify component tests cover owner full log, regular member own entries, non-member refusal, account activity, and no edit controls
- [x] 5.3 Verify the frontend build and browser tests pass for the audit screens and the Operations screen without pruning

## 6. Pelican activity compatibility

- [x] 6.1 Adapt the `add-pelican-parity` activity-log plan and tasks to the shared audit sink and closed event vocabulary, implement the operational `activity_logs` feed and subjects through the sink, route Wings shim daemon activity ingestion through it, and keep activity retention away from audit entries; verify tests cover daemon event storage, foreign server rejection, unparseable timestamp preservation, administrative entries hidden from user and server feeds, and retention leaving audit entries
- [x] 6.2 Point webhook event subscriptions at the shared closed event enum so audit and activity events cannot drift; verify catalog tests cover every event and reject unknown events

## 7. Documentation and verification

- [x] 7.1 Update `docs/agents/rest-api.md` with the audit routes and cursor pagination, `docs/agents/architecture.md` with the audit crates, `docs/agents/interface.md` with the audit screens, and `docs/agents/base.md` with the audit capability when archived; verify documented routes and behavior match OpenAPI and the specs
- [x] 7.2 Run `just verify` and verify formatting, lint, unit, database, API E2E, and browser suites are green
- [x] 7.3 Run `openspec validate --all --strict` and verify the change and all specs are valid

## Workflow follow-up

- Archive the change after review and update the capability map in `docs/agents/base.md`.
