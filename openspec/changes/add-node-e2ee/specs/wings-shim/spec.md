# Spec Delta

## MODIFIED Requirements

### Requirement: Daemon endpoint authentication
Every daemon-facing endpoint SHALL require a valid E2EE envelope authenticated by the calling node's registered identity, scoped to the requesting node. A request with a missing, invalid, revoked, or foreign-node identity SHALL be refused with 403, and a server addressed by the request SHALL belong to the calling node, or to one of the two nodes of an active transfer. The local Wings token SHALL NOT be accepted by the panel as a substitute for node identity.

#### Scenario: Foreign node refused
- **WHEN** a node requests details for a server that belongs to another node
- **THEN** the response is 403

#### Scenario: Expired credential refused
- **WHEN** a request uses an expired transfer credential
- **THEN** the response is 403

#### Scenario: Revoked node identity refused
- **WHEN** a request uses a revoked node identity
- **THEN** the response is 403

#### Scenario: Token-only request refused
- **WHEN** a request carries only the node bearer token without a valid E2EE envelope
- **THEN** the response is 403

#### Scenario: Registered node identity accepted
- **WHEN** a node sends an E2EE envelope authenticated by its registered identity for its own server
- **THEN** the request is accepted

### Requirement: Node holds no client data

The node's instance records, shim, and providers SHALL carry only what an instance needs to run — provider id, kind, resources, image, network addresses, and game runtime spec — and SHALL NOT carry the owner, user accounts, passwords, SSH keys, billing data, or display labels.

#### Scenario: No user accounts on the node

- **WHEN** a server with an owner, subusers, and SFTP users exists
- **THEN** none of those accounts appear in any node-side record

#### Scenario: SFTP login answered by the panel

- **WHEN** Wings posts an SFTP login to the shim
- **THEN** the shim forwards it to the panel over the node's E2EE transport and returns the panel's answer

#### Scenario: Refusal recorded by the panel

- **WHEN** the panel refuses an SFTP login
- **THEN** the panel records the refusal as an activity event
