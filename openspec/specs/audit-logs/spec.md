# Audit Logs Specification

## Purpose

Append-only records of who did what, for administrators, servers, users, logins, IPs, and API calls.

## Requirements

### Requirement: Administrator log
Every administrative action SHALL be recorded in the append-only audit log with actor, role, action, subject, organization when applicable, redacted parameters, outcome, address, and time. The log SHALL be filterable by actor, action, organization, subject, outcome, and time. Administrator self-actions SHALL be recorded, actions on an organization SHALL appear in both feeds, and administrators SHALL NOT delete, prune, or modify entries.

#### Scenario: Action recorded
- **WHEN** an administrator changes a setting
- **THEN** an admin log entry records the actor, the actor's role, the change, and the outcome

#### Scenario: Entries deleted
- **WHEN** an administrator tries to delete admin log entries through the API or interface
- **THEN** the request is refused and the entries remain

#### Scenario: Administrator self-action recorded
- **WHEN** an administrator changes their own password or profile
- **THEN** an audit entry records the action against the administrator's own account

#### Scenario: Administrator action on organization recorded
- **WHEN** an administrator changes an organization's settings or deletes the organization
- **THEN** the entry records the organization as subject and appears in the organization audit log

### Requirement: Server and user logs
Operations on a server (create, edit, power, rebuild, clone, migrate, resize, backup, restore, suspend, delete) and on users (create, edit, suspend, delete) SHALL be recorded per subject and SHALL be listable by subject and time range. Every server, node, and organization status transition SHALL be recorded with the previous status, the new status, the cause, and the actor or system that caused it, including automatic transitions.

#### Scenario: Server history listed
- **WHEN** an administrator opens a server's log
- **THEN** its operations appear newest first

#### Scenario: Status transition recorded
- **WHEN** a server changes from running to suspended
- **THEN** an entry records the previous status, the new status, the reason, and the actor or system

#### Scenario: User operation recorded
- **WHEN** an administrator deletes a user
- **THEN** an entry records the administrator as actor and the user as subject

### Requirement: Login and IP logs
Login attempts SHALL be recorded with the attempted identifier, resolved user, address, outcome, and time, including successful and failed logins, second-factor challenges, logouts, password changes, and session revocations. IP allocation, release, and change SHALL be recorded in the IP log. Both SHALL be filterable and SHALL NOT be deleted or pruned through the application.

#### Scenario: Failed login recorded
- **WHEN** a login attempt fails
- **THEN** a login log entry records the attempt, the client address, and its failure outcome without revealing whether the identifier or the password was wrong

#### Scenario: Prune old entries
- **WHEN** an administrator tries to prune old login or IP entries through the application
- **THEN** the request is refused and the entries remain

#### Scenario: Session revocation recorded
- **WHEN** a user revokes a device session or changes their password
- **THEN** an entry records the actor, the session or account, and the outcome

#### Scenario: IP change recorded
- **WHEN** an IP allocation is created, changed, or released
- **THEN** the IP log records the change, the actor, and the subject

### Requirement: API logs
Every API call authenticated with API credentials that have logging enabled SHALL be recorded with the credential id, the credential owner, the endpoint, the parameters with secrets redacted, the result, the client address, and the time. A refused IP allowlist check SHALL be recorded even when logging is disabled. The API log SHALL be listable by credential, organization, and time range and SHALL NOT be deleted or pruned through the application.

#### Scenario: API call logged
- **WHEN** a client calls the API with a credential that has logging enabled
- **THEN** an API log entry records the call, the credential, the owner, and the result

#### Scenario: Allowlist refusal logged
- **WHEN** a client calls the API from an address outside the credential's allowlist
- **THEN** the API log records the refused call and the credential

#### Scenario: Organization credential scoped
- **WHEN** an organization-owned credential reads the API log
- **THEN** only entries for that organization's credential appear

### Requirement: Log rotation and archived notes
Audit entries SHALL be retained indefinitely by the application and SHALL NOT be rotated, archived away, pruned, or deleted through the application or interface. Storage capacity SHALL be managed by direct database administration. When a server with notes is deleted, its notes SHALL be appended to the audit log before removal.

#### Scenario: Rotation bounds storage
- **WHEN** the audit log grows large
- **THEN** the application rotates and prunes nothing and the entries remain

#### Scenario: Rotation settings saved
- **WHEN** an administrator looks for audit log rotation or pruning settings
- **THEN** no such setting or control is offered

#### Scenario: Server notes archived
- **WHEN** a server with archive notes is deleted
- **THEN** the notes are recorded in an audit entry before the server is removed

### Requirement: Audit entry record and redaction
Each audit entry SHALL record its id, sequence, timestamps, category, event, outcome, actor context, organization, subjects, source, correlation and intent ids, changed fields, redacted properties, and client address and user agent. Secrets SHALL be redacted from every field, properties SHALL be bounded, and an unchanged save SHALL create no entry.

#### Scenario: Changed field records previous and new values
- **WHEN** an administrator changes a node's memory limit
- **THEN** the audit entry identifies the node as subject and shows the previous and new limit values

#### Scenario: Secret value redacted
- **WHEN** an administrator rotates a database host password
- **THEN** the audit entry records that the password changed and omits both password values

#### Scenario: Unchanged save skipped
- **WHEN** an administrator saves a record without changing any field
- **THEN** no audit entry is created

#### Scenario: Actor context captured
- **WHEN** an administrator acts through a browser session or an API token
- **THEN** the entry records the actor id, display label, role, authentication method, and token id when a token was used, plus the client address and user agent

#### Scenario: Organization context captured
- **WHEN** an action targets an organization or one of its resources
- **THEN** the entry carries the organization id and every affected subject

### Requirement: Organization audit log
An organization's audit log SHALL record its creation, settings, membership, invitations, role changes, ownership transfers, API keys, and every member, administrator, token, or system action affecting it. Owners and admins SHALL read the full log, a regular member SHALL read only entries where they are the actor, and a non-member SHALL receive 404.

#### Scenario: Organization creation recorded
- **WHEN** a user creates an organization
- **THEN** an entry records the creator as owner and the organization as subject

#### Scenario: Member role change recorded
- **WHEN** an organization owner changes a member's role
- **THEN** an entry shows the member, the previous role, the new role, and the acting owner

#### Scenario: Invitation lifecycle recorded
- **WHEN** an invitation is sent, accepted, rejected, or expires
- **THEN** an entry records the event, the invited address or user, the role, and the outcome

#### Scenario: Administrator action on organization recorded
- **WHEN** an administrator updates or deletes an organization
- **THEN** the entry appears in the administrator audit feed and in the organization's audit log

#### Scenario: Regular member sees own entries only
- **WHEN** a regular organization member reads the organization audit log
- **THEN** only entries where that member is the actor appear

#### Scenario: Outsider refused
- **WHEN** a user who is not a member requests an organization's audit log
- **THEN** the response is 404

### Requirement: System decision audit
Automatic decisions SHALL be recorded with the system as actor, the decision event, the rule or policy, the triggering inputs, the affected subject and organization, and the outcome, including auto-suspension, failed jobs, maintenance and status transitions, transfer timeouts, retention, and interrupted-operation recovery.

#### Scenario: Automatic suspension recorded
- **WHEN** a server is suspended by the CPU auto-suspend policy
- **THEN** an entry records the system actor, the policy threshold, the triggering sample, and the server and organization

#### Scenario: Failed installation recorded
- **WHEN** a provisioning or installation job fails
- **THEN** an entry records the system actor, the failure reason, and the affected server and organization

#### Scenario: Interrupted operation recorded
- **WHEN** startup reconciliation finds an intent without an outcome
- **THEN** an entry records the system actor and an interrupted outcome linked to that intent

### Requirement: Append-only and tamper-evident storage
The audit log SHALL be append-only: no application operation, endpoint, or interface SHALL update or delete an entry, and the database SHALL reject such writes except under direct privileged maintenance. Each entry SHALL be hash-chained to the previous one, an integrity check SHALL report the first broken entry, and corrections SHALL be new entries.

#### Scenario: Update refused
- **WHEN** code attempts to modify an existing audit entry
- **THEN** the database rejects the attempt and the entry is unchanged

#### Scenario: Delete refused
- **WHEN** an administrator calls `DELETE /api/v1/logs` or the interface attempts to remove entries
- **THEN** the request is refused with 405 and no entry is removed

#### Scenario: Tampering detected
- **WHEN** an audit entry is altered or removed directly in the database and the integrity check runs
- **THEN** the check reports the first broken entry and the chain is not reported as valid

#### Scenario: Correction appended
- **WHEN** an earlier entry needs correction
- **THEN** a new entry references the corrected entry and the original remains unchanged

### Requirement: Crash-safe capture
Database mutations and their audit entries SHALL commit in one transaction, and a privileged mutation whose audit write fails SHALL roll back. Operations with external side effects SHALL append a durable intent before the effect and an outcome after; reconciliation SHALL append an interrupted outcome for orphaned intents. Appends SHALL be idempotent by event id and ordered by sequence.

#### Scenario: Mutation and audit commit together
- **WHEN** a state mutation commits
- **THEN** its audit entry is present in the same committed transaction

#### Scenario: Audit failure rolls back mutation
- **WHEN** the audit entry cannot be written during a privileged mutation
- **THEN** the mutation fails and the database state is unchanged

#### Scenario: Crash between intent and outcome
- **WHEN** the panel stops after appending an intent and before appending an outcome
- **THEN** the intent remains and reconciliation appends an interrupted outcome after restart

#### Scenario: Retry does not duplicate
- **WHEN** the same audit event id is appended twice
- **THEN** one entry exists

### Requirement: Server-side audit authorization and scoping
Audit queries SHALL derive the caller from the verified session or token and enforce scope server-side: node restrictions for the global feed, organization roles for the organization feed, own entries for the account feed, and owner limits for API tokens. Client-supplied ids SHALL NOT widen access, cross-organization requests SHALL return 404, and responses SHALL be `Cache-Control: no-store`.

#### Scenario: Switching organization id refused
- **WHEN** a member of one organization requests the audit log of another organization by changing the organization id
- **THEN** the response is 404 and no entries from the other organization are returned

#### Scenario: Node-restricted administrator scoped
- **WHEN** an administrator restricted to one node reads the global audit feed
- **THEN** only entries for that node's servers and resources appear

#### Scenario: Organization token confined
- **WHEN** an organization-owned API token requests the audit log of a different organization
- **THEN** the response is 404

#### Scenario: Client address hidden
- **WHEN** a regular organization member reads the organization audit log
- **THEN** entries omit client addresses and user agents other than the caller's own

#### Scenario: Server administrator client details hidden
- **WHEN** hiding administrator activity is enabled and a non-administrator reads a server audit feed
- **THEN** entries by administrators who are not the owner or a subuser omit client addresses and user agents while the actions remain visible

#### Scenario: Pagination stable under appends
- **WHEN** new entries are appended while a caller pages through the audit log with a cursor
- **THEN** later pages continue from the cursor without skipping or duplicating entries

### Requirement: Audit query endpoints
The panel SHALL expose `GET /api/v1/logs`, `GET /api/v1/logs/{id}`, `GET /api/v1/logs/integrity`, `GET /api/v1/organizations/{id}/audit-logs`, `GET /api/v1/me/audit-logs`, and `GET /api/v1/servers/{id}/audit-logs`, and SHALL NOT expose `DELETE /api/v1/logs`. Endpoints SHALL support server-side filters, search, cursor pagination, page-numbered pagination with `page`, `per_page`, and `meta.total`, problem+json errors, and OpenAPI documentation.

#### Scenario: Administrator lists entries
- **WHEN** an administrator holding `log list` requests the global audit log
- **THEN** entries appear newest first with the applied filters and a next cursor

#### Scenario: Administrator pages through entries
- **WHEN** an administrator requests `page=2&per_page=50`
- **THEN** the second page appears newest first with `meta.total` equal to the number of matching entries

#### Scenario: Search narrows entries
- **WHEN** a caller supplies a search term
- **THEN** only entries whose event, category, outcome, or actor label contains the term appear

#### Scenario: Entry detail requires permission
- **WHEN** a caller without `log view` requests one audit entry
- **THEN** the response is 403

#### Scenario: Delete endpoint absent
- **WHEN** a caller sends `DELETE /api/v1/logs`
- **THEN** the response is 405

#### Scenario: Own activity feed
- **WHEN** a user requests their own audit log
- **THEN** only entries where that user is the actor appear

#### Scenario: Server audit feed
- **WHEN** the owner requests the server audit feed
- **THEN** entries for that server appear newest first with a next cursor

#### Scenario: Endpoints documented
- **WHEN** the OpenAPI document is fetched
- **THEN** every audit endpoint and its error responses are documented

### Requirement: Audit interface views
The administration area SHALL provide a permission-gated Audit Logs screen with filters and an entry detail view, the organization area SHALL provide an Audit Log view scoped by membership, and account settings SHALL provide an activity view for the caller's own entries. No view SHALL offer delete, prune, or edit controls, and all SHALL use the shared interface primitives and data grid.

#### Scenario: Administrator opens audit logs
- **WHEN** an administrator holding `log list` opens the Audit Logs screen
- **THEN** entries appear in the data grid and the filters narrow the result server-side

#### Scenario: Entry detail shows changes
- **WHEN** an administrator opens an entry that changed a record
- **THEN** the detail view shows the previous and new values, actor, subjects, and outcome

#### Scenario: No delete controls
- **WHEN** an administrator opens the Audit Logs screen or an organization audit view
- **THEN** no delete, prune, or edit control is rendered

#### Scenario: Organization audit view
- **WHEN** an organization owner opens the organization Audit Log view
- **THEN** the organization's entries appear

#### Scenario: Member sees own activity
- **WHEN** a regular organization member opens the organization Audit Log view
- **THEN** only that member's entries appear

#### Scenario: Account activity view
- **WHEN** a user opens the activity view in account settings
- **THEN** the user's own entries appear

#### Scenario: Navigation follows permission
- **WHEN** an administrator lacks `log list`
- **THEN** the Audit Logs section is not offered in administration navigation

### Requirement: Pelican activity compatibility
Pelican-parity operational events SHALL be stored in the same immutable audit ledger and closed event vocabulary as administrative, organization, security, system, and task events. Legacy operational activity feeds and daemon ingestion SHALL read and write the audit ledger, while the interface SHALL present Audit Logs as the single event history; operational events SHALL NOT be pruned by an activity retention process.

#### Scenario: Daemon event stored
- **WHEN** a node reports a file write event for one of its servers
- **THEN** an audit entry records the event with the agent as source and the server as subject

#### Scenario: Foreign server ignored
- **WHEN** a node reports an event for a server on another node
- **THEN** the event is not stored

#### Scenario: Administrative audit hidden from user feed
- **WHEN** an administrator acts on a server and a user reads that server's activity feed
- **THEN** the administrative audit entry appears in the server feed with administrator client details redacted when hiding administrator activity is enabled and does not appear in account feeds

#### Scenario: Activity retention leaves audit entries
- **WHEN** panel settings are saved after activity retention is changed
- **THEN** no audit entry is removed

#### Scenario: Administrator action visible in server feed
- **WHEN** an administrator acts on a server and a user reads that server's audit feed
- **THEN** the action appears with administrator client details redacted when hiding administrator activity is enabled

### Requirement: Unified event ledger
The panel SHALL store administrative, security, organization, operational activity, and task lifecycle events in the single immutable audit ledger. A separate activity log store SHALL NOT exist. Legacy activity feed endpoints SHALL return projections of audit entries and SHALL NOT write or query a separate log table.

#### Scenario: Operational event stored in audit ledger
- **WHEN** a user renames a server
- **THEN** an audit entry exists with the rename event, actor, server subject, and old and new names, and no separate activity record exists

#### Scenario: Legacy activity feed is a projection
- **WHEN** a caller reads the legacy server activity feed
- **THEN** the response is derived from audit entries for that server and no activity table is queried

#### Scenario: Audit entries are not pruned
- **WHEN** panel settings are saved with an activity retention value
- **THEN** no audit entry is deleted and the ledger remains intact

### Requirement: Task lifecycle audit
Every asynchronous task transition SHALL append an audit entry with the task id as subject, the task type, the server or node context, the actor or system, the outcome, and the failure reason when the task fails. Queued, started, succeeded, failed, and cancelled transitions SHALL each be recorded once.

#### Scenario: Task queued
- **WHEN** a rebuild task is queued
- **THEN** an audit entry records the queued transition with the task and server subjects

#### Scenario: Task succeeded
- **WHEN** a backup task succeeds
- **THEN** an audit entry records the succeeded transition with the task subject and outcome

#### Scenario: Task failed
- **WHEN** a task fails with an error
- **THEN** an audit entry records the failed transition, the error reason, and a failure outcome

#### Scenario: Task cancelled
- **WHEN** an administrator cancels an active task
- **THEN** an audit entry records the cancelled transition and the acting administrator

### Requirement: Server feed administrator client redaction
A server audit feed SHALL always include administrator actions. When hiding administrator activity is enabled, a non-administrator server viewer SHALL NOT see client addresses, user agents, or other client details for entries performed by administrators who are neither the server owner nor a subuser of that server; the action, actor, subjects, outcome, and changes SHALL remain visible.

#### Scenario: Administrator action remains visible
- **WHEN** hiding administrator activity is enabled and an administrator acts on a server they do not own
- **THEN** the server feed includes the action with the administrator actor and omits the client address and user agent

#### Scenario: Owner client details remain visible
- **WHEN** hiding administrator activity is enabled and the server owner acts on their server
- **THEN** the server feed shows the owner's entry with client details

#### Scenario: Administrator viewer sees client details
- **WHEN** an administrator reads the server feed with hiding administrator activity enabled
- **THEN** administrator entries include client addresses and user agents

### Requirement: Server audit feed
`GET /api/v1/servers/{id}/audit-logs` SHALL return that server's audit entries newest first with cursor pagination and filters, limited to the server's read scope. A caller without server read access SHALL receive 404 and a client-supplied server filter SHALL NOT widen the feed. Administrator actions SHALL always appear; hiding administrator activity SHALL redact administrator client details for non-administrator viewers who are not the owner or a subuser.

#### Scenario: Owner lists server activity
- **WHEN** the owner requests the server's audit feed
- **THEN** entries recorded for that server appear newest first and entries for other servers do not

#### Scenario: Stranger refused
- **WHEN** a user who may not read the server requests its audit feed
- **THEN** the response is 404

#### Scenario: Server filter cannot widen
- **WHEN** the caller adds a different server filter to the request
- **THEN** the response contains only entries for the path server

#### Scenario: Admin sees full client details
- **WHEN** an administrator reads a server's audit feed
- **THEN** entries include client addresses and user agents

#### Scenario: Non-admin client details hidden
- **WHEN** hiding administrator activity is enabled and a non-administrator reads an administrator entry on the server feed
- **THEN** the entry omits client address and user agent while the action remains visible

#### Scenario: Owner client details visible
- **WHEN** a server owner reads the server feed with hiding administrator activity enabled
- **THEN** the owner's own entries keep their client details

### Requirement: Server Activity Log page
The server detail SHALL provide an Activity Log page backed by the server audit feed (`GET /api/v1/servers/{id}/audit-logs`) in place of the power-history view, with no delete, prune, or edit controls.

#### Scenario: Activity Log page replaces power history
- **WHEN** the user opens the server's Activity Log page
- **THEN** the server audit feed renders in the shared data grid and no power-history page is offered

#### Scenario: Activity Log respects permissions
- **WHEN** a user without activity read access opens the server
- **THEN** the Activity Log page link is not offered

#### Scenario: Activity Log reads audit feed
- **WHEN** the Activity Log page loads
- **THEN** it requests `/api/v1/servers/{id}/audit-logs` and does not request the legacy activity endpoint

### Requirement: Audit Logs screen
The administration audit ledger SHALL render on the unified Audit Logs screen at `/admin/audit-logs` under Monitoring, gated by `log list` for the list and `log view` for entry details, and `/admin/activity-logs` SHALL redirect to `/admin/audit-logs`. The screen SHALL keep server-side filters, search, page-numbered paging through the shared data grid, entry detail, no delete, prune, or edit controls, and the live Tasks queue.

#### Scenario: Administrator opens the audit ledger
- **WHEN** an administrator holding `log list` opens `/admin/audit-logs`
- **THEN** the Audit Logs section lists entries newest first with filters, search, page-numbered paging, and entry details

#### Scenario: Old audit route redirects
- **WHEN** an administrator opens `/admin/activity-logs`
- **THEN** the interface redirects to `/admin/audit-logs`

#### Scenario: Audit section hidden without log list
- **WHEN** an administrator lacks `log list`
- **THEN** the Audit Logs section and Audit Logs navigation entry are not offered and the audit endpoint is not requested
