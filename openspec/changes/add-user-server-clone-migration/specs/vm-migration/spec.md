# Spec Delta

## ADDED Requirements

### Requirement: Migration safeguards
Migration SHALL be refused with 409 while the server is locked, in rescue mode, or in any state other than running or stopped. A migration destination node SHALL fall within the caller's node scope; a node outside it SHALL be refused as not found.

#### Scenario: Rescue server migration refused
- **WHEN** the owner migrates a server in rescue mode
- **THEN** the response is 409

#### Scenario: Busy server migration refused
- **WHEN** the owner migrates a server in any state other than running or stopped
- **THEN** the response is 409

#### Scenario: Destination outside node scope refused
- **WHEN** a node-restricted caller migrates to a node outside their scope
- **THEN** the response is 404

## MODIFIED Requirements

### Requirement: Server migration
A server's owner, an organization member, an administrator with `server update`, or a subuser with `settings.migrate` SHALL migrate a server to another node in the same cluster, live when supported and offline otherwise. A failed migration SHALL leave the server on its original node with the reason recorded. Migration SHALL require a different node of matching virtualization, no passthrough devices, and sufficient destination capacity.

#### Scenario: Offline migration
- **WHEN** the owner migrates a stopped server to another node
- **THEN** the server runs on the destination node and its record names the new node

#### Scenario: Live migration
- **WHEN** the owner migrates a running server in live mode
- **THEN** the server remains running on the destination node after the transfer

#### Scenario: Migration failure
- **WHEN** the destination node cannot receive the server
- **THEN** the server remains on the source node and the error is recorded

#### Scenario: Migration to same node refused
- **WHEN** the destination node equals the current node
- **THEN** the response is 422

#### Scenario: Different virtualization refused
- **WHEN** the destination node runs a different virtualization kind than the server
- **THEN** the response is 422

#### Scenario: Locked server migration refused
- **WHEN** the owner migrates a locked server
- **THEN** the response is 409

#### Scenario: Passthrough server migration refused
- **WHEN** the owner migrates a server that has a USB or PCI passthrough device attached
- **THEN** the response is 409

#### Scenario: Insufficient destination RAM refused
- **WHEN** the destination node lacks enough free RAM for the server
- **THEN** the response is 409

#### Scenario: Insufficient destination storage refused
- **WHEN** no destination storage pool has enough free space for the server disk
- **THEN** the response is 409

#### Scenario: Live migration unsupported refused
- **WHEN** live migration is requested for a server whose virtualization does not support it
- **THEN** the response is 422

#### Scenario: Subuser with migration permission migrates
- **WHEN** a subuser holding `settings.migrate` migrates the server
- **THEN** the migration is accepted

#### Scenario: Subuser without migration permission refused
- **WHEN** a subuser without `settings.migrate` calls the migration endpoint
- **THEN** the response is 403

#### Scenario: Organization member migrates organization server
- **WHEN** a member of the owning organization migrates its server
- **THEN** the migration is accepted and the server remains owned by the organization

#### Scenario: Administrator without server update refused
- **WHEN** an administrator without `server update` who is not the owner or a permitted subuser calls the migration endpoint
- **THEN** the response is 403

### Requirement: Migration state and events
A server SHALL enter the migrating state while a migration runs and SHALL reject power and lifecycle actions during that state. Starting, completing, and failing a migration SHALL each record an activity event; the requested event SHALL name the initiating actor and the source and destination nodes, and the succeeded and failed events SHALL name the destination node or the failure reason.

#### Scenario: Power refused during migration
- **WHEN** the owner tries to stop a migrating server
- **THEN** the response is 409

#### Scenario: Migration logged
- **WHEN** the owner starts a migration and it completes
- **THEN** the server Activity Log records a migration requested event with the owner as actor and the source and destination nodes, and a migration succeeded event with the destination node

#### Scenario: Migration failure logged
- **WHEN** a migration fails on the destination node
- **THEN** the server Activity Log records a migration failed event with the failure reason
