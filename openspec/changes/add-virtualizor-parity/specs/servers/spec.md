# Spec Delta

## MODIFIED Requirements

### Requirement: Server record
Every server SHALL have a unique id, an owner, a hosting node, a name, a kind (VM, container, or game), a resource spec of CPU cores, memory and disk, an image, and provider-specific extras. A resource spec with a non-positive value SHALL be rejected. A server SHALL also carry an optional hostname, the OS template or ISO it was created from, notes, tags, a lock flag, a rescue flag, bandwidth limit and usage, network speed caps, a VPS plan reference, and advanced VM configuration in its extras.

#### Scenario: Valid record accepted
- **WHEN** a server is created with a positive resource spec
- **THEN** the record carries owner, node, name, kind, resources, image, and extras

#### Scenario: Non-positive resource rejected
- **WHEN** a server is created with zero or negative CPU cores, memory, or disk
- **THEN** creating the record fails with a validation error

#### Scenario: Lifecycle fields stored
- **WHEN** a server is created with a hostname and template
- **THEN** the record carries both and defaults its lock and rescue flags to off

### Requirement: Server state machine
A server SHALL be in exactly one state: `provisioning`, `running`, `stopped`, `error`, `deleting`, `rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`, or `restoring_backup`. The permitted transitions are `provisioning → running`, `running → stopped`, `stopped → running`, and from any state to `error` or `deleting`, plus the lifecycle transitions in the requirement "Lifecycle state transitions". A transition outside this set SHALL be rejected with a conflict error.

#### Scenario: Provisioning completes
- **WHEN** a provisioning server is marked as running
- **THEN** its state becomes `running`

#### Scenario: Stop and restart
- **WHEN** a running server is stopped and then started again
- **THEN** its state goes `running → stopped → running`

#### Scenario: Invalid transition rejected
- **WHEN** a provisioning server is marked as stopped
- **THEN** the transition is rejected with a conflict error and the state stays `provisioning`

#### Scenario: Failure from any state
- **WHEN** a server in any state is marked as errored with a reason
- **THEN** its state becomes `error` and the record carries the failure reason

### Requirement: Server endpoints
`GET /servers` SHALL list the caller's servers (administrators see all and may filter by owner, tag, kind, and state); create, read, update, and delete follow the resource conventions of the API, with creation and deletion returning 202 in the provisioning/deleting state. The server detail SHALL expose rebuild, clone, resize, migrate, rescue, lock, hostname, root password, notes, tags, volumes, ISOs, and firewall as subresources governed by their capabilities.

#### Scenario: Owner sees only their servers
- **WHEN** two users each own a server and one lists servers
- **THEN** only that user's server appears

#### Scenario: Lifecycle subresources exposed
- **WHEN** the owner opens a server
- **THEN** the lifecycle operations the owner has permission for are available on the detail

## ADDED Requirements

### Requirement: Lifecycle state transitions
A server SHALL allow lifecycle transitions between `running` or `stopped` and each of `rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`, and `restoring_backup`, and back to `running` or `stopped` respectively, as listed in the scenarios. Each transition SHALL be a method on the server entity and SHALL reject anything outside the set with a conflict.

#### Scenario: Rebuild round trip
- **WHEN** a running server is rebuilt and the node succeeds
- **THEN** its state goes `running → rebuilding → running`

#### Scenario: Migration round trip
- **WHEN** a stopped server is migrated and the destination succeeds
- **THEN** its state goes `stopped → migrating → stopped` on the new node

#### Scenario: Resize round trip
- **WHEN** a stopped server is resized and the node succeeds
- **THEN** its state goes `stopped → resizing → stopped`
