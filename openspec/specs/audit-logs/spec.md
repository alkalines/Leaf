# Audit Logs Specification

## Purpose

Append-only records of who did what, for administrators, servers, users, logins, IPs, and API calls.

## Requirements

### Requirement: Administrator log
Every administrative action SHALL be recorded with actor, action, subject, parameters, result, and time. The log SHALL be append-only and SHALL be filterable by actor, action, and time range. An administrator SHALL delete selected entries or all entries for a range.

#### Scenario: Action recorded
- **WHEN** an administrator changes a setting
- **THEN** an admin log entry records the actor, the change, and the outcome

#### Scenario: Entries deleted
- **WHEN** an administrator deletes admin log entries
- **THEN** the selected entries are removed and the deletion is recorded

### Requirement: Server and user logs
Operations on a server (create, edit, power, rebuild, clone, migrate, resize, backup, restore, suspend, delete) and on users (create, edit, suspend, delete) SHALL be recorded per subject and SHALL be listable by subject and time range.

#### Scenario: Server history listed
- **WHEN** an administrator opens a server's log
- **THEN** its operations appear newest first

### Requirement: Login and IP logs
Login attempts SHALL be recorded with user, address, success, and time. IP allocation, release, and change SHALL be recorded in the IP log. Both SHALL be filterable and SHALL be prunable by age by an administrator.

#### Scenario: Failed login recorded
- **WHEN** a login attempt fails
- **THEN** a login log entry records the attempt and its failure

#### Scenario: Prune old entries
- **WHEN** an administrator prunes entries older than the retention
- **THEN** only entries within the retention remain

### Requirement: API logs
Every API call authenticated with API credentials that have logging enabled SHALL be recorded with the credential, endpoint, parameters, and result. The API log SHALL be listable by credential and time range and SHALL respect the same pruning. A refused IP allowlist check SHALL be recorded even when logging is disabled.

#### Scenario: API call logged
- **WHEN** a client calls the API with a credential that has logging enabled
- **THEN** an API log entry records the call

#### Scenario: Allowlist refusal logged
- **WHEN** a client calls the API from an address outside the credential's allowlist
- **THEN** the API log records the refused call

### Requirement: Log rotation and archived notes
Panel log storage SHALL rotate by size or age so logs remain bounded. An administrator SHALL configure rotation for admin, VPS, login, and API logs, and SHALL archive notes attached to servers into the admin log before deletion.

#### Scenario: Rotation bounds storage
- **WHEN** a log exceeds the rotation threshold
- **THEN** older entries move to the archive or are pruned per configuration

#### Scenario: Rotation settings saved
- **WHEN** an administrator saves log rotation settings
- **THEN** the rotation applies to the selected log types
