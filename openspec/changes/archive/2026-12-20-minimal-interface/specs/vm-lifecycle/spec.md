# Spec Delta

## MODIFIED Requirements

### Requirement: Server clone
An administrator SHALL clone a server, stopped or running, into a new server on the same node or a chosen node; non-administrators SHALL be refused. The clone SHALL copy the source configuration, image, resources, and optionally its disks. A live clone SHALL use an internal snapshot and SHALL fail if the snapshot cannot be created. The new server SHALL appear in provisioning and follow the normal provisioning flow. Cloning a locked server SHALL be refused.

#### Scenario: Clone stopped server
- **WHEN** an administrator clones a stopped server with disks included
- **THEN** a new server is created with the same configuration and becomes running

#### Scenario: Non-administrator clone refused
- **WHEN** a non-administrator requests a clone of their server
- **THEN** the response is 403

#### Scenario: Live clone snapshot failure
- **WHEN** a live clone cannot create the snapshot
- **THEN** the clone fails with the snapshot reason and no new server remains

#### Scenario: Clone name collision
- **WHEN** the clone name matches an existing server on the node
- **THEN** the request is rejected with 409

#### Scenario: Clone of locked server refused
- **WHEN** an administrator clones a locked server
- **THEN** the response is 409
