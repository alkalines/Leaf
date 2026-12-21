# node-configuration Specification

## Purpose

The node-local configuration file, panel-owned desired revisions, atomic hot reload, and multiple data roots.

## Requirements

### Requirement: Node configuration ownership and schema

The node SHALL own a versioned configuration file with bootstrap settings, the last accepted desired document, and applied-revision bookkeeping. The panel SHALL own desired revisions; bootstrap fields SHALL never be overwritten by a push.

#### Scenario: Config carries its sections and version

- **WHEN** the node's configuration file is read
- **THEN** it reports a schema version plus bootstrap, desired, and applied sections

#### Scenario: Bootstrap survives a push

- **WHEN** the panel pushes a desired configuration
- **THEN** the node keeps its bootstrap fields such as node id, listen address, and PKI paths unchanged

#### Scenario: Unsupported schema rejected

- **WHEN** a node receives a configuration with an unsupported schema version
- **THEN** it rejects the document and keeps its current configuration

### Requirement: Desired revision validation and push

The panel SHALL save each node configuration change as a numbered revision with a digest and push the latest revision over the node port. The node SHALL validate it locally, reject invalid or stale revisions with structured errors, and never accept an older revision.

#### Scenario: Valid revision applied

- **WHEN** the panel pushes a new valid revision
- **THEN** the node validates and applies it and reports the resulting applied revision

#### Scenario: Invalid revision rejected

- **WHEN** a pushed revision names a missing path, a colliding subnet, or an unsupported capability
- **THEN** the node rejects it with field errors and keeps the last good configuration

#### Scenario: Stale revision rejected

- **WHEN** a push carries a revision older than the node's applied revision
- **THEN** the node returns a conflict naming its current revision

#### Scenario: Offline changes coalesce to the latest revision

- **WHEN** the node reconnects after several panel changes
- **THEN** the panel pushes only the latest revision and each change remains audited

#### Scenario: Same revision is a no-op

- **WHEN** the same revision and digest are pushed again
- **THEN** the node reports no change

### Requirement: Atomic apply and rollback

The node SHALL apply a desired revision per subsystem in order (data roots, pools, network and subnets, firewall, features), atomically replace the config file, and roll back applied subsystems on failure. If rollback fails it SHALL keep the previous file, mark the subsystem degraded, and fail closed for new exposure.

#### Scenario: Subsystem failure rolls back

- **WHEN** a later subsystem fails during apply
- **THEN** earlier applied subsystems are reverted and the previous configuration is restored

#### Scenario: Config file replacement is atomic

- **WHEN** the node writes the new configuration
- **THEN** it writes a temporary file and renames it so an interrupted write leaves the previous file intact

#### Scenario: Rollback failure marks degraded

- **WHEN** rollback itself fails
- **THEN** the previous file is kept, the subsystem is reported degraded, and new exposure is refused

#### Scenario: Firewall applies last and fails closed

- **WHEN** the firewall step fails during apply
- **THEN** existing filtering is preserved and new exposure is refused

### Requirement: Hot reload without restart

Consumers of node configuration SHALL read an immutable snapshot per applied revision. Changes that do not require restart SHALL take effect without restarting the agent or unrelated instances. Changes requiring restart SHALL be rejected at validation and reported as restart-required.

#### Scenario: New workload uses the new configuration

- **WHEN** a data root or subnet changes and an instance is created afterward
- **THEN** the new instance uses the new values without an agent restart

#### Scenario: Existing workloads continue

- **WHEN** an unrelated configuration change is applied
- **THEN** running instances keep running unchanged

#### Scenario: Restart-required change rejected

- **WHEN** a push changes bootstrap, PKI, provider topology, or a pool driver
- **THEN** the node rejects it and reports restart-required

#### Scenario: Concurrent applies are serialized

- **WHEN** two configuration applies arrive together
- **THEN** the node serializes them and rejects the stale one

### Requirement: Multiple data roots

The node config SHALL define named data roots with purposes (volumes, backups, archives, temp, media), each with a path and optional reserve. The panel SHALL assign placement to a root on the same node; the node SHALL report root health, capacity, and writability.

#### Scenario: Multiple roots configured

- **WHEN** the panel configures separate volumes and backups roots
- **THEN** the node exposes both and uses each for its purpose

#### Scenario: Placement on an unknown or unhealthy root rejected

- **WHEN** a workload is placed on a root that is absent, full, or read-only
- **THEN** the panel rejects the placement and names the root

#### Scenario: Root health reported

- **WHEN** a configured root becomes missing, read-only, or full
- **THEN** the node reports it unavailable and the panel stops new placement on it

#### Scenario: Migration between roots

- **WHEN** a workload moves from one root to another
- **THEN** the node reports progress and commits the new placement only after verification

### Requirement: Secrets are references only

Node config and observed state SHALL contain no secrets. Credentials SHALL be file references or delivered just in time, and certificates and keys SHALL be referenced by path and never embedded in the config document.

#### Scenario: Config contains no secret

- **WHEN** the configuration and desired document are inspected
- **THEN** they contain no passwords, tokens, private keys, or S3 secrets

#### Scenario: Credential reference resolves

- **WHEN** the node needs a referenced credential
- **THEN** it reads the referenced file with restricted permissions

#### Scenario: Secret field refused

- **WHEN** a desired document includes a secret field
- **THEN** the node rejects the document or ignores the field without storing the value
