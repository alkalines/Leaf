# panel-health Specification

## Purpose

Checks that report whether the panel and its nodes are healthy, shown in the admin area and at a dedicated endpoint.

## Requirements

### Requirement: Health checks
The panel SHALL run health checks covering debug mode in production, environment, cache, database, database driver extension, runtime version and extensions, queue, scheduler, used disk space, writable paths, applied migrations, the installation marker, the existence of a Root Admin, the presence of the panel's application encryption key, panel version, and each node's reported software version.

#### Scenario: Database down fails check
- **WHEN** the database is unreachable
- **THEN** the database check reports failure

#### Scenario: Old node reported
- **WHEN** a node reports a version below the configured minimum
- **THEN** the node check reports the node as incompatible

#### Scenario: Non-version treated as current
- **WHEN** a node reports a non-version software value
- **THEN** the node check treats it as current

#### Scenario: No nodes skipped
- **WHEN** the installation has no nodes
- **THEN** the node check is skipped rather than failed

#### Scenario: Missing admin reported
- **WHEN** no account holds Root Admin
- **THEN** the admin check reports failure

#### Scenario: Unwritable path reported
- **WHEN** the panel cannot write its data directory
- **THEN** the writable-path check reports failure

#### Scenario: Missing encryption key reported
- **WHEN** the panel has no configured application encryption key
- **THEN** the key check reports failure

#### Scenario: Scheduler stale reported
- **WHEN** the scheduler has not run within its window
- **THEN** the scheduler check reports failure

### Requirement: Health page and endpoint
An administrator with health view permission SHALL open a health page listing every check with its status and refresh the checks. The panel SHALL expose a health endpoint reporting overall status, optionally protected by a configured secret.

#### Scenario: Admin sees status
- **WHEN** an administrator opens the health page
- **THEN** each check appears with its status and failed checks are highlighted

#### Scenario: Refresh reruns checks
- **WHEN** the administrator refreshes
- **THEN** the checks run again and the page reflects the new results

#### Scenario: Protected endpoint
- **WHEN** a request reaches the health endpoint without the configured secret
- **THEN** the response is 403
