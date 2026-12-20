# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
