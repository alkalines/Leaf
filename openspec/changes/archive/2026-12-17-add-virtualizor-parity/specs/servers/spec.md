# Spec Delta

## MODIFIED Requirements

### Requirement: Server record
Every server SHALL have a unique id, an owner, a hosting node, a name, a kind (VM, container, or game), a resource spec of CPU cores, memory and disk, an image, and provider-specific extras. A resource spec with a non-positive value SHALL be rejected. A server SHALL also carry an optional hostname, the OS template or ISO it was created from, notes, tags, lock and rescue flags, bandwidth limit and usage, speed caps, a plan reference, suspension flags, and advanced VM configuration in its extras.

#### Scenario: Valid record accepted
- **WHEN** a server is created with a positive resource spec
- **THEN** the record carries owner, node, name, kind, resources, image, and extras

#### Scenario: Non-positive resource rejected
- **WHEN** a server is created with zero or negative CPU cores, memory, or disk
- **THEN** creating the record fails with a validation error

#### Scenario: Organization-owned server
- **WHEN** a server is created with an organization as its owner
- **THEN** the record carries that organization as its owner

#### Scenario: Lifecycle fields stored
- **WHEN** a server is created with a hostname and template
- **THEN** the record carries both and defaults its lock and rescue flags to off

### Requirement: Server state machine
A server SHALL be in exactly one state: `provisioning`, `running`, `stopped`, `error`, `deleting`, `rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`, `restoring_backup`, or `suspended`. The permitted transitions are `provisioning → running`, `running → stopped`, `stopped → running`, and from any state to `error` or `deleting`, plus the lifecycle and suspension transitions. A transition outside this set SHALL be rejected with a conflict error.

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

#### Scenario: Suspension round trip
- **WHEN** a running server is suspended and later unsuspended
- **THEN** its state goes `running → suspended → stopped` and unsuspension returns it to `stopped`

### Requirement: Server endpoints
`GET /servers` SHALL list the caller's servers (personal and organization-owned); administrators see all and may filter by owner, organization, tag, kind, and state. Create, read, update, and delete follow API conventions, with creation and deletion returning 202. The server detail SHALL expose rebuild, clone, resize, migrate, rescue, lock, hostname, root password, notes, tags, volumes, ISOs, and firewall as subresources governed by their capabilities.

#### Scenario: Owner sees only their servers
- **WHEN** two users each own a server and one lists servers
- **THEN** only that user's server appears

#### Scenario: Admin filters by organization
- **WHEN** an administrator lists servers filtered by an organization
- **THEN** only that organization's servers appear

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

### Requirement: Suspension
An administrator SHALL suspend a server, which stops the instance and marks it suspended; an administrator or the owner SHALL unsuspend it, which clears suspension and leaves the instance stopped until started. A suspended server SHALL refuse user power and lifecycle actions with 409. Suspension SHALL be recorded as an activity event.

#### Scenario: Suspend running server
- **WHEN** an administrator suspends a running server
- **THEN** the instance stops and the server reports suspended

#### Scenario: Suspended server refuses power
- **WHEN** the owner tries to start a suspended server
- **THEN** the response is 409

#### Scenario: Unsuspend clears suspension
- **WHEN** an administrator unsuspends a suspended server
- **THEN** the server reports not suspended and can be started
