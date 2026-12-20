# Spec Delta

## ADDED Requirements

### Requirement: Audit Logs navigation and server activity page
The administration navigation SHALL offer Audit Logs under Monitoring instead of Activity Logs. The server detail Activity Log page SHALL render the server audit feed from `GET /api/v1/servers/{id}/audit-logs` in the shared data grid and SHALL NOT request the legacy activity endpoint.

#### Scenario: Admin navigation names Audit Logs
- **WHEN** an administrator with a log or monitoring permission opens the administration navigation
- **THEN** Audit Logs appears under Monitoring and links to `/admin/audit-logs`

#### Scenario: Server Activity Log reads the audit feed
- **WHEN** a user with activity read opens a server's Activity Log page
- **THEN** the interface requests `/api/v1/servers/{id}/audit-logs` and renders the entries

#### Scenario: Legacy activity endpoint not requested
- **WHEN** the server Activity Log page loads
- **THEN** the interface does not request `/api/v1/servers/{id}/activity`
