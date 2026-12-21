# transfers Specification

## Purpose

Moving a server between nodes, individually or in batches, preserving its files and configuration.

## Requirements

### Requirement: Single server transfer
An administrator SHALL start a transfer of a server to a target node, choosing target allocations and optionally which backups to move. The transfer SHALL require the server to be installed, not suspended, not restoring a backup, and without an active transfer, and SHALL require the target node to have capacity for the server's resources including overallocation. New allocations SHALL be reserved only when free on the target node; a partial reservation SHALL release them and fail.

#### Scenario: Transfer starts
- **WHEN** an administrator transfers an installed server to a node with capacity
- **THEN** a transfer record exists as in progress and target allocations are reserved

#### Scenario: Target lacks capacity
- **WHEN** the target node cannot host the server's resources
- **THEN** the request fails with 406 and no allocation is reserved

#### Scenario: Busy server refused
- **WHEN** a transfer is requested while the server is suspended or already transferring
- **THEN** the response is 409

#### Scenario: Partial allocation claim rolled back
- **WHEN** one of the requested allocations is taken
- **THEN** the request fails and any already-claimed allocations are released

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

### Requirement: Transfer cancellation
An administrator SHALL cancel an in-progress transfer. Cancellation SHALL mark the transfer finished and ask the node to stop the transfer; cancelling with no active transfer SHALL fail with 406. A transfer SHALL block power and reinstall actions while active.

#### Scenario: Cancel active transfer
- **WHEN** an administrator cancels an in-progress transfer
- **THEN** the transfer is finished and the node receives a cancel request

#### Scenario: Cancel without transfer
- **WHEN** an administrator cancels a server with no active transfer
- **THEN** the response is 406

#### Scenario: Power blocked during transfer
- **WHEN** a power action is requested during an active transfer
- **THEN** the response is 409

### Requirement: Batch transfer
An administrator SHALL transfer multiple servers from one node to another as a batch, choosing running servers to stop first and backups to move. A batch requires different source and target nodes, no other running batch on either node, aggregate target capacity, and free target addresses and ports. Each item progresses through queued, stopping, transferring, successful, failed, or cancelled, running servers restart after the batch, and the next item starts when the current reports.

#### Scenario: Batch moves servers
- **WHEN** an administrator starts a batch for two servers and both transfers succeed
- **THEN** both servers are on the target node and the batch is completed

#### Scenario: Conflicting batch refused
- **WHEN** a batch is requested while another batch runs on either node
- **THEN** the response is 409

#### Scenario: Aggregate capacity checked
- **WHEN** the target node cannot hold the sum of the batch's servers
- **THEN** the request fails with 406 and no item starts

#### Scenario: Batch cancel
- **WHEN** an administrator cancels a running batch
- **THEN** the active item is aborted, queued items are cancelled, and the batch is cancelled

#### Scenario: Running servers restarted
- **WHEN** a batch with running servers settles
- **THEN** servers that were running before are started again

### Requirement: Batch timeout
A batch item waiting on a server transfer SHALL time out after the configured batch timeout and be marked failed, after which the batch continues with the remaining items. A timeout of zero SHALL wait without limit.

#### Scenario: Batch item times out
- **WHEN** an item's transfer does not finish within the configured timeout
- **THEN** the item is marked failed and the batch continues with remaining items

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
