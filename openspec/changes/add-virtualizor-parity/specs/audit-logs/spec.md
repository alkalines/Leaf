# Spec Delta

## Purpose

Append-only records of who did what, for administrators, servers, users, logins, IPs, and API calls.

## ADDED Requirements

### Requirement: Administrator log
Every administrative action SHALL be recorded with actor, action, subject, parameters, result, and time. The log SHALL be append-only and SHALL be filterable by actor, action, and time range.

#### Scenario: Action recorded
- **WHEN** an administrator changes a setting
- **THEN** an admin log entry records the actor, the change, and the outcome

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
Every API call authenticated with API credentials SHALL be recorded with the credential, endpoint, parameters, and result. The API log SHALL be listable by credential and time range and SHALL respect the same pruning.

#### Scenario: API call logged
- **WHEN** a client calls the API with credentials
- **THEN** an API log entry records the call

### Requirement: Log rotation and archived notes
Panel log storage SHALL rotate by size or age so logs remain bounded. An administrator SHALL archive notes attached to servers into the admin log before deletion.

#### Scenario: Rotation bounds storage
- **WHEN** a log exceeds the rotation threshold
- **THEN** older entries move to the archive or are pruned per configuration
