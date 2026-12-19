# Spec Delta

## ADDED Requirements

### Requirement: Server audit feed
`GET /api/v1/servers/{id}/audit-logs` SHALL return the audit entries recorded for that server newest first with cursor pagination and the audit filters, limited to the server's read scope. A caller who may not read the server SHALL receive 404. A client-supplied server filter SHALL NOT widen the feed, and non-administrators SHALL NOT see client details for entries by other actors.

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
- **WHEN** a non-administrator reads another actor's entry on the server feed
- **THEN** the entry omits client address and user agent

### Requirement: Server Activity Log page
The server detail SHALL provide an Activity Log page backed by the server's operational activity feed (`GET /api/v1/servers/{id}/activity`) in place of the power-history view, with no delete, prune, or edit controls. The server audit feed endpoint remains available for audit consumers.

#### Scenario: Activity Log page replaces power history
- **WHEN** the user opens the server's Activity Log page
- **THEN** the operational activity feed renders in the shared data grid and no power-history page is offered

#### Scenario: Activity Log respects permissions
- **WHEN** a user without activity read access opens the server
- **THEN** the Activity Log page link is not offered

## MODIFIED Requirements

### Requirement: Audit query endpoints
The panel SHALL expose `GET /api/v1/logs`, `GET /api/v1/logs/{id}`, `GET /api/v1/logs/integrity`, `GET /api/v1/organizations/{id}/audit-logs`, `GET /api/v1/me/audit-logs`, and `GET /api/v1/servers/{id}/audit-logs`, and SHALL NOT expose `DELETE /api/v1/logs`. Endpoints SHALL support server-side filters, cursor pagination, problem+json errors, and OpenAPI documentation.

#### Scenario: Administrator lists entries
- **WHEN** an administrator holding `log list` requests the global audit log
- **THEN** entries appear newest first with the applied filters and a next cursor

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
