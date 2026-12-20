# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
