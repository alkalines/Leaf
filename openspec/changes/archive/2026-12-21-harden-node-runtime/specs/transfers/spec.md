# Spec Delta

## MODIFIED Requirements

### Requirement: Transfer callbacks and completion

The old node SHALL be told to transfer the server to the new node with a panel-signed asymmetric grant scoped to that transfer. On success from the new node, the panel moves the server, releases old allocations, moves listed backups, deletes unlisted local backups, and marks the transfer successful. Failure from either node marks it failed and frees reserved allocations. Callbacks and progress SHALL arrive over the node channel with acknowledgement and deduplication.

#### Scenario: Success from new node

- **WHEN** the new node reports transfer success
- **THEN** the server points to the new node and allocation, old allocations are free, and the transfer is successful

#### Scenario: Listed backups move

- **WHEN** a transfer lists two backups and the new node reports success
- **THEN** the listed backups point to the new node and unlisted local backups are removed

#### Scenario: Backup on another node untouched

- **WHEN** a backup is stored on a node other than the old node
- **THEN** the transfer leaves it unchanged

#### Scenario: Failure releases reservations

- **WHEN** either node reports failure
- **THEN** the transfer is failed and the target allocations are free

#### Scenario: Success from old node refused

- **WHEN** the old node reports transfer success
- **THEN** the report is rejected

#### Scenario: Late failure ignored

- **WHEN** a failure report arrives after the transfer succeeded
- **THEN** the completed transfer is not modified

#### Scenario: Replayed transfer grant refused

- **WHEN** a transfer grant is presented a second time
- **THEN** the node refuses the second use

## ADDED Requirements

### Requirement: Transfer byte path

Transfer bytes SHALL travel through the panel relay or a panel-issued scoped object-store grant. No direct node-to-node channel SHALL exist.

#### Scenario: Panel relays transfer bytes

- **WHEN** a server transfers between two nodes
- **THEN** the bytes travel between each node and the panel, not directly between nodes

#### Scenario: Scoped object-store grant

- **WHEN** the panel chooses an object store for a transfer
- **THEN** each node receives a scoped grant for its part of the transfer

#### Scenario: No direct node-to-node connection

- **WHEN** one node attempts to connect directly to another node for a transfer
- **THEN** the connection is refused
