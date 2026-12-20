# Spec Delta

## ADDED Requirements

### Requirement: Clone safeguards
Cloning SHALL be refused with 409 while the source is locked, in rescue mode, or in any state other than running or stopped. A chosen destination node SHALL exist, be online, serve the server's kind, and fall within the caller's node scope.

#### Scenario: Clone in rescue refused
- **WHEN** the owner clones a server in rescue mode
- **THEN** the response is 409

#### Scenario: Clone while busy refused
- **WHEN** the owner clones a server in any state other than running or stopped
- **THEN** the response is 409

#### Scenario: Clone destination offline refused
- **WHEN** the caller chooses a destination node that is offline
- **THEN** the response is 409

#### Scenario: Clone destination wrong kind refused
- **WHEN** the caller chooses a destination node that does not serve the server's kind
- **THEN** the response is 422

#### Scenario: Clone destination outside node scope refused
- **WHEN** a node-restricted caller clones onto a node outside their scope
- **THEN** the response is 404

#### Scenario: Clone destination unknown refused
- **WHEN** the caller names a destination node that does not exist
- **THEN** the response is 404

### Requirement: Clone state and events
The source server SHALL enter the `cloning` state while a clone runs and SHALL return to its prior state when the operation finishes. Starting, completing, and failing a clone SHALL record activity events naming the initiating actor, the source server, the new server when one was created, and the failure reason when it fails.

#### Scenario: Clone records activity with the caller
- **WHEN** the owner clones a running server
- **THEN** the server Activity Log records clone requested and clone succeeded events with the owner as actor and the new server id

#### Scenario: Failed clone records reason and actor
- **WHEN** the node fails a clone requested by the owner
- **THEN** the server Activity Log records a clone failed event with the owner as actor and the node's failure reason

#### Scenario: Source state restored after clone
- **WHEN** a clone of a running server finishes or fails
- **THEN** the source server returns to running

## MODIFIED Requirements

### Requirement: Server clone
A server's owner, an organization member, an administrator with `server update`, or a subuser with `settings.clone` SHALL clone a server, stopped or running, into a new server on the same node or a chosen node. The clone SHALL keep the source owner, copy its configuration, image, resources, and requested disks, and follow provisioning. A live clone SHALL use an internal snapshot.

#### Scenario: Clone stopped server
- **WHEN** the owner clones a stopped server with disks included
- **THEN** a new server is created with the same configuration and becomes running

#### Scenario: Live clone snapshot failure
- **WHEN** a live clone cannot create the snapshot
- **THEN** the clone fails with the snapshot reason, no new server remains, and the source returns to its prior state

#### Scenario: Clone name collision
- **WHEN** the clone name matches an existing server on the node
- **THEN** the request is rejected with 409

#### Scenario: Clone of locked server refused
- **WHEN** the owner clones a locked server
- **THEN** the response is 409

#### Scenario: Clone blank name rejected
- **WHEN** the caller submits a blank clone name
- **THEN** the response is 422

#### Scenario: Subuser with clone permission clones
- **WHEN** a subuser holding `settings.clone` clones the server
- **THEN** the clone is accepted and owned by the source server's owner

#### Scenario: Subuser without clone permission refused
- **WHEN** a subuser without `settings.clone` calls the clone endpoint
- **THEN** the response is 403

#### Scenario: Organization member clones organization server
- **WHEN** a member of the owning organization clones its server
- **THEN** the clone is accepted and remains owned by the organization

#### Scenario: Administrator without server update refused
- **WHEN** an administrator without `server update` who is not the owner or a permitted subuser calls the clone endpoint
- **THEN** the response is 403

#### Scenario: Non-administrator clone refused
- **WHEN** a non-administrator who is not the owner, a permitted organization member, or a subuser with `settings.clone` requests a clone
- **THEN** the response is 403
