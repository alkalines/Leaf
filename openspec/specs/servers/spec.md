# Servers Specification

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## Requirements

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

### Requirement: Servers persist across restarts
The system SHALL store servers durably so that a server created before a restart can be found by id afterwards, still referencing its owner and node, with its state and, when set, its provider id and failure reason.

#### Scenario: Server survives a restart
- **WHEN** a server is saved and the system restarts
- **THEN** the server can be found by id with the same owner, node, kind, state, and extras

### Requirement: Allocations persist and belong to one server
The system SHALL store port allocations per node, each with an ip and port, optionally bound to a server. Binding an allocation already bound to another server SHALL fail.

#### Scenario: Allocation bound and found
- **WHEN** an allocation is created on a node and bound to a server
- **THEN** the allocation can be found with its ip, port, and server

#### Scenario: Double binding rejected
- **WHEN** an allocation already bound to a server is bound to another server
- **THEN** the binding fails with a conflict error

### Requirement: Power actions leave a trace
The system SHALL store a record for every requested power action with the requesting user, the action, and its outcome, so the history of a server's power actions can be read later. A failed action record carries the error.

#### Scenario: Action recorded with outcome
- **WHEN** a power action is requested and completes
- **THEN** its record shows the requesting user, the action, and the completed status

#### Scenario: Failed action carries the error
- **WHEN** a power action fails
- **THEN** its record shows the failed status and the error text

### Requirement: Only the owner or an admin may act on a server
Reading, changing, powering, or deleting a server SHALL be allowed only to its owner (the owning user, or a member of the owning organization according to their role) or to an administrator. Any other user is refused.

#### Scenario: Owner reads their server
- **WHEN** the owner asks for their server
- **THEN** the server is returned

#### Scenario: Stranger refused
- **WHEN** a user who is neither the owner nor an administrator asks for the server
- **THEN** the request is refused as if the server did not exist

#### Scenario: Organization member allowed
- **WHEN** a member of the owning organization asks for the server
- **THEN** the server is returned

### Requirement: A server needs a live node
Creating a server SHALL require choosing a node that is online. A request naming an offline or unknown node SHALL be rejected.

#### Scenario: Online node accepted
- **WHEN** a server is created on an online node
- **THEN** the request is accepted and provisioning starts

#### Scenario: Offline node rejected
- **WHEN** a server is created naming an offline node
- **THEN** the request is rejected with a conflict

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

### Requirement: Power actions over HTTP
`POST /servers/{id}/power-actions` SHALL enqueue start, stop, restart, or kill and return 202; `GET /servers/{id}/power-actions` SHALL return the history.

#### Scenario: Power action accepted
- **WHEN** a valid action is posted for the caller's server
- **THEN** the response is 202 and the action appears in the history

#### Scenario: Invalid action rejected
- **WHEN** an action outside the set is posted
- **THEN** the response is 422 problem+json

### Requirement: Live stats endpoint
`GET /servers/{id}/stats/stream` SHALL stream instance stats over WebSocket, restricted to the server's owner or an administrator.

#### Scenario: Owner receives stats
- **WHEN** the owner opens a server's stats stream
- **THEN** stats messages keep arriving while it is open

#### Scenario: Stranger cannot stream
- **WHEN** a user who is neither owner nor admin opens a server's stats stream
- **THEN** the connection is refused

### Requirement: Server list and creation
The interface SHALL list the user's servers with their state, and offer a creation dialog that names the node, kind, and resources. A created server appears in the list in the provisioning state and updates to running as provisioning completes.

#### Scenario: Create through the interface
- **WHEN** the user fills the creation dialog and submits it
- **THEN** the server appears in the list and becomes running without a manual refresh

#### Scenario: Only own servers listed
- **WHEN** a regular user opens the server list
- **THEN** only their servers appear

### Requirement: Server detail with power and charts
The server detail SHALL show the server's state, offer start, stop, restart, and kill, and chart live stats from the stats stream while the page is open. State shown follows the API, never a client-side guess.

#### Scenario: Power from the detail screen
- **WHEN** the user presses stop on a running server
- **THEN** the detail reflects the stop once the API reports it

#### Scenario: Charts update live
- **WHEN** the detail screen is open for a running server
- **THEN** the chart gains points as stats arrive

### Requirement: The interface implements no business rule
The interface SHALL derive what it shows from API responses and SHALL NOT decide authorization, state transitions, or validation outcomes on its own.

#### Scenario: Refused action surfaces the API error
- **WHEN** the API refuses an action the interface offered
- **THEN** the interface shows the API's error instead of pretending the action succeeded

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

